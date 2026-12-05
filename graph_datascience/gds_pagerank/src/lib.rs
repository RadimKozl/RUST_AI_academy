use csv::ReaderBuilder;
use petgraph::Direction;
use petgraph::graph::{DiGraph, NodeIndex};
use petgraph::visit::EdgeRef;
use plotters::prelude::*;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum PageRankError {
    #[error("failed to read CSV '{path}': {message}")]
    CsvRead { path: String, message: String },
    #[error("failed to write file '{path}': {message}")]
    FileWrite { path: String, message: String },
    #[error("invalid PageRank config: {0}")]
    InvalidConfig(String),
    #[error("seed node '{0}' was not found in the graph")]
    UnknownSeedNode(String),
}

#[derive(Debug, Deserialize, Clone)]
pub struct TrafficRow {
    #[serde(rename = "Src_Node")]
    pub src_node: String,
    #[serde(rename = "Dst_Node")]
    pub dst_node: String,
    #[serde(rename = "Fwd_Bytes")]
    pub fwd_bytes: Option<f64>,
    #[serde(rename = "Bwd_Bytes")]
    pub bwd_bytes: Option<f64>,
    #[serde(rename = "Label")]
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkNode {
    pub name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FlowEdge {
    pub flow_count: usize,
    pub attack_count: usize,
    pub total_bytes: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageRankWeightBy {
    Uniform,
    FlowCount,
    TotalBytes,
    AttackCount,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PageRankConfig {
    /// Damping factor `d` in (0.0, 1.0), typically 0.85.
    pub damping: f64,
    pub max_iterations: usize,
    pub tolerance: f64,
    pub weight_by: PageRankWeightBy,
    /// Empty = standard global PageRank; non-empty = Personalized PageRank (PPR) seeded on these nodes.
    pub personalization_seeds: Vec<String>,
}

impl Default for PageRankConfig {
    fn default() -> Self {
        Self {
            damping: 0.85,
            max_iterations: 100,
            tolerance: 1e-9,
            weight_by: PageRankWeightBy::FlowCount,
            personalization_seeds: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct NodeRankSummary {
    pub rank: usize,
    pub node: String,
    pub score: f64,
    pub in_flows: usize,
    pub out_flows: usize,
    pub in_attacks: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PageRankReport {
    pub weight_by: PageRankWeightBy,
    pub damping: f64,
    pub seeds: Vec<String>,
    pub iterations_run: usize,
    pub converged: bool,
    pub l1_delta: f64,
    pub rankings: Vec<NodeRankSummary>,
}

pub fn load_traffic_rows<P: AsRef<Path>>(path: P) -> Result<Vec<TrafficRow>, PageRankError> {
    let path_ref = path.as_ref();
    let mut reader = ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_path(path_ref)
        .map_err(|e| PageRankError::CsvRead {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let mut rows = Vec::new();
    for rec in reader.deserialize::<TrafficRow>() {
        let row = rec.map_err(|e| PageRankError::CsvRead {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;
        rows.push(row);
    }
    Ok(rows)
}

pub fn build_traffic_graph(rows: &[TrafficRow]) -> DiGraph<NetworkNode, FlowEdge> {
    let mut names = BTreeSet::new();
    for r in rows {
        let s = r.src_node.trim();
        let d = r.dst_node.trim();
        if !s.is_empty() {
            names.insert(s.to_string());
        }
        if !d.is_empty() {
            names.insert(d.to_string());
        }
    }

    let mut graph = DiGraph::new();
    let mut idx_map = BTreeMap::new();
    for name in names {
        let idx = graph.add_node(NetworkNode { name: name.clone() });
        idx_map.insert(name, idx);
    }

    #[derive(Default)]
    struct Acc {
        flows: usize,
        attacks: usize,
        bytes: f64,
    }

    let mut edges: BTreeMap<(NodeIndex, NodeIndex), Acc> = BTreeMap::new();
    for r in rows {
        let s = r.src_node.trim();
        let d = r.dst_node.trim();
        if s.is_empty() || d.is_empty() {
            continue;
        }
        let u = idx_map[s];
        let v = idx_map[d];
        let entry = edges.entry((u, v)).or_default();
        entry.flows += 1;
        if r.label.trim() != "Normal" {
            entry.attacks += 1;
        }
        entry.bytes += r.fwd_bytes.unwrap_or(0.0) + r.bwd_bytes.unwrap_or(0.0);
    }

    for ((u, v), acc) in edges {
        graph.add_edge(
            u,
            v,
            FlowEdge {
                flow_count: acc.flows,
                attack_count: acc.attacks,
                total_bytes: acc.bytes,
            },
        );
    }

    graph
}

fn edge_weight(w: &FlowEdge, by: PageRankWeightBy) -> f64 {
    match by {
        PageRankWeightBy::Uniform => 1.0,
        PageRankWeightBy::FlowCount => w.flow_count as f64,
        PageRankWeightBy::TotalBytes => w.total_bytes.max(0.0),
        PageRankWeightBy::AttackCount => w.attack_count as f64,
    }
}

pub fn compute_pagerank(
    graph: &DiGraph<NetworkNode, FlowEdge>,
    cfg: &PageRankConfig,
) -> Result<PageRankReport, PageRankError> {
    if !(0.0 < cfg.damping && cfg.damping < 1.0) {
        return Err(PageRankError::InvalidConfig(
            "damping must be strictly between 0.0 and 1.0".into(),
        ));
    }
    if cfg.max_iterations == 0 {
        return Err(PageRankError::InvalidConfig(
            "max_iterations must be >= 1".into(),
        ));
    }
    if cfg.tolerance <= 0.0 {
        return Err(PageRankError::InvalidConfig(
            "tolerance must be > 0.0".into(),
        ));
    }

    let n = graph.node_count();
    if n == 0 {
        return Ok(PageRankReport {
            weight_by: cfg.weight_by,
            damping: cfg.damping,
            seeds: cfg.personalization_seeds.clone(),
            iterations_run: 0,
            converged: true,
            l1_delta: 0.0,
            rankings: Vec::new(),
        });
    }

    let mut name_to_idx = BTreeMap::new();
    for idx in graph.node_indices() {
        name_to_idx.insert(graph[idx].name.clone(), idx.index());
    }

    // Build teleportation / personalization distribution p (sums to 1.0)
    let mut teleport = vec![0.0; n];
    if cfg.personalization_seeds.is_empty() {
        let uniform = 1.0 / (n as f64);
        teleport.fill(uniform);
    } else {
        let mut unique_seeds = BTreeSet::new();
        for s in &cfg.personalization_seeds {
            let trimmed = s.trim();
            let &idx = name_to_idx
                .get(trimmed)
                .ok_or_else(|| PageRankError::UnknownSeedNode(trimmed.to_string()))?;
            unique_seeds.insert(idx);
        }
        let share = 1.0 / (unique_seeds.len() as f64);
        for idx in unique_seeds {
            teleport[idx] = share;
        }
    }

    // Precompute weighted outgoing transitions
    let mut out_transitions: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n];
    for u in graph.node_indices() {
        let mut raw = Vec::new();
        let mut total_w = 0.0;
        for e in graph.edges_directed(u, Direction::Outgoing) {
            let w = edge_weight(e.weight(), cfg.weight_by);
            if w > 0.0 {
                raw.push((e.target().index(), w));
                total_w += w;
            }
        }
        if total_w > 0.0 {
            out_transitions[u.index()] = raw
                .into_iter()
                .map(|(v, w)| (v, w / total_w))
                .collect();
        }
    }

    let mut rank = teleport.clone();
    let mut next_rank = vec![0.0; n];
    let mut iterations_run = 0;
    let mut converged = false;
    let mut l1_delta = 0.0;

    for iter in 1..=cfg.max_iterations {
        iterations_run = iter;
        next_rank.fill(0.0);

        let mut dangling_mass = 0.0;
        for u in 0..n {
            if out_transitions[u].is_empty() {
                dangling_mass += rank[u];
            } else {
                let ru = rank[u];
                for &(v, prob) in &out_transitions[u] {
                    next_rank[v] += cfg.damping * ru * prob;
                }
            }
        }

        let redistributed = cfg.damping * dangling_mass + (1.0 - cfg.damping);
        for i in 0..n {
            next_rank[i] += redistributed * teleport[i];
        }

        l1_delta = rank
            .iter()
            .zip(next_rank.iter())
            .map(|(a, b)| (a - b).abs())
            .sum();

        std::mem::swap(&mut rank, &mut next_rank);

        if l1_delta <= cfg.tolerance {
            converged = true;
            break;
        }
    }

    let mut summaries: Vec<NodeRankSummary> = graph
        .node_indices()
        .map(|idx| {
            let in_edges: Vec<_> = graph.edges_directed(idx, Direction::Incoming).collect();
            let out_edges: Vec<_> = graph.edges_directed(idx, Direction::Outgoing).collect();
            NodeRankSummary {
                rank: 0,
                node: graph[idx].name.clone(),
                score: rank[idx.index()],
                in_flows: in_edges.iter().map(|e| e.weight().flow_count).sum(),
                out_flows: out_edges.iter().map(|e| e.weight().flow_count).sum(),
                in_attacks: in_edges.iter().map(|e| e.weight().attack_count).sum(),
            }
        })
        .collect();

    summaries.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.node.cmp(&b.node))
    });
    for (i, item) in summaries.iter_mut().enumerate() {
        item.rank = i + 1;
    }

    Ok(PageRankReport {
        weight_by: cfg.weight_by,
        damping: cfg.damping,
        seeds: cfg.personalization_seeds.clone(),
        iterations_run,
        converged,
        l1_delta,
        rankings: summaries,
    })
}

pub fn render_pagerank_report(report: &PageRankReport, top_n: usize) -> String {
    let mode = if report.seeds.is_empty() {
        "Global PageRank".to_string()
    } else {
        format!("Personalized PageRank (seeds: {})", report.seeds.join(", "))
    };

    let mut out = String::new();
    let _ = writeln!(out, "=== {mode} | weight: {:?} ===", report.weight_by);
    let _ = writeln!(
        out,
        "Damping: {:.2} | Iterations: {} | Converged: {} | L1 delta: {:.2e}",
        report.damping, report.iterations_run, report.converged, report.l1_delta
    );
    let _ = writeln!(
        out,
        "{:<5} {:<24} {:>12} {:>10} {:>10} {:>10}",
        "Rank", "Node", "Score", "InFlows", "OutFlows", "InAttacks"
    );

    for item in report.rankings.iter().take(top_n) {
        let _ = writeln!(
            out,
            "{:<5} {:<24} {:>12.6} {:>10} {:>10} {:>10}",
            item.rank, item.node, item.score, item.in_flows, item.out_flows, item.in_attacks
        );
    }

    out
}

pub fn write_pagerank_report_file<P: AsRef<Path>>(
    report: &PageRankReport,
    top_n: usize,
    path: P,
) -> Result<(), PageRankError> {
    let path_ref = path.as_ref();
    let text = render_pagerank_report(report, top_n);
    fs::write(path_ref, text).map_err(|e| PageRankError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })
}

pub fn write_pagerank_chart<P: AsRef<Path>>(
    report: &PageRankReport,
    top_n: usize,
    output_png: P,
) -> Result<(), PageRankError> {
    let path_ref = output_png.as_ref();
    let items: Vec<(String, f64)> = report
        .rankings
        .iter()
        .take(top_n)
        .map(|r| (r.node.clone(), r.score))
        .collect();

    let max_score = items
        .iter()
        .map(|(_, s)| *s)
        .fold(0.0_f64, f64::max)
        .max(1e-6);

    let title = if report.seeds.is_empty() {
        format!("Top {} Global PageRank ({:?})", items.len(), report.weight_by)
    } else {
        format!(
            "Top {} Personalized PageRank [{}] ({:?})",
            items.len(),
            report.seeds.join(","),
            report.weight_by
        )
    };

    let root = BitMapBackend::new(path_ref, (1120, 560)).into_drawing_area();
    root.fill(&WHITE).map_err(|e| PageRankError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })?;

    let mut chart = ChartBuilder::on(&root)
        .caption(&title, ("sans-serif", 22).into_font())
        .margin(20)
        .x_label_area_size(65)
        .y_label_area_size(70)
        .build_cartesian_2d(0usize..items.len().max(1), 0.0..(max_score * 1.15))
        .map_err(|e| PageRankError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    chart
        .configure_mesh()
        .y_desc("PageRank score")
        .x_label_formatter(&|idx| {
            items
                .get(*idx)
                .map(|(name, _)| name.clone())
                .unwrap_or_default()
        })
        .draw()
        .map_err(|e| PageRankError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let color = if report.seeds.is_empty() {
        BLUE.mix(0.78).filled()
    } else {
        RED.mix(0.78).filled()
    };

    chart
        .draw_series(items.iter().enumerate().map(|(i, (_, score))| {
            Rectangle::new([(i, 0.0), (i + 1, *score)], color)
        }))
        .map_err(|e| PageRankError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    root.present().map_err(|e| PageRankError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })?;

    Ok(())
}