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
pub enum LinkPredError {
    #[error("failed to read CSV '{path}': {message}")]
    CsvRead { path: String, message: String },
    #[error("failed to write file '{path}': {message}")]
    FileWrite { path: String, message: String },
    #[error("source node '{0}' not found in graph")]
    SourceNotFound(String),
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

#[derive(Debug, Clone, PartialEq)]
pub struct LinkPredictionConfig {
    pub source_node: String,
    pub walks_per_node: usize,
    pub max_steps: usize,
    pub seed: u64,
}

impl Default for LinkPredictionConfig {
    fn default() -> Self {
        Self {
            source_node: "Ext_Attacker".to_string(),
            walks_per_node: 500,
            max_steps: 4,
            seed: 42,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PredictedLink {
    pub rank: usize,
    pub source: String,
    pub target: String,
    pub common_neighbors: usize,
    pub adamic_adar: f64,
    pub random_walk_prob: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LinkPredictionReport {
    pub source_node: String,
    pub walks_per_node: usize,
    pub max_steps: usize,
    pub candidate_count: usize,
    pub predictions: Vec<PredictedLink>,
    pub rw_predictions: Vec<PredictedLink>,
}

struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn next_usize(&mut self, upper: usize) -> usize {
        if upper == 0 {
            0
        } else {
            (self.next_u64() as usize) % upper
        }
    }
}

pub fn load_traffic_rows<P: AsRef<Path>>(path: P) -> Result<Vec<TrafficRow>, LinkPredError> {
    let path_ref = path.as_ref();
    let mut reader = ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_path(path_ref)
        .map_err(|e| LinkPredError::CsvRead {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let mut rows = Vec::new();
    for rec in reader.deserialize::<TrafficRow>() {
        let row = rec.map_err(|e| LinkPredError::CsvRead {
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

pub fn compute_link_predictions(
    graph: &DiGraph<NetworkNode, FlowEdge>,
    cfg: &LinkPredictionConfig,
) -> Result<LinkPredictionReport, LinkPredError> {
    let n = graph.node_count();
    let src_idx = graph
        .node_indices()
        .find(|&idx| graph[idx].name == cfg.source_node)
        .map(|idx| idx.index())
        .ok_or_else(|| LinkPredError::SourceNotFound(cfg.source_node.clone()))?;

    let mut adj: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); n];
    for u in graph.node_indices() {
        let ui = u.index();
        for e in graph.edges_directed(u, Direction::Outgoing) {
            let vi = e.target().index();
            if ui != vi {
                adj[ui].insert(vi);
                adj[vi].insert(ui);
            }
        }
    }

    // Random walk visit counter from src_idx
    let mut visits = vec![0usize; n];
    let mut rng = SplitMix64::new(cfg.seed);
    let total_walks = cfg.walks_per_node.max(1);
    let steps = cfg.max_steps.max(1);

    for _ in 0..total_walks {
        let mut cur = src_idx;
        for _step in 0..steps {
            let neighbors: Vec<usize> = adj[cur].iter().copied().collect();
            if neighbors.is_empty() {
                break;
            }
            let pick = rng.next_usize(neighbors.len());
            cur = neighbors[pick];
            if cur != src_idx {
                visits[cur] += 1;
            }
        }
    }

    let total_step_samples = (total_walks * steps).max(1) as f64;
    let src_neighbors = &adj[src_idx];

    let mut predictions = Vec::new();
    for v in 0..n {
        if v == src_idx || src_neighbors.contains(&v) {
            continue;
        }

        let v_neighbors = &adj[v];
        let mut cn = 0usize;
        let mut aa = 0.0;

        for &w in src_neighbors.intersection(v_neighbors) {
            let deg_w = adj[w].len();
            if deg_w > 1 {
                cn += 1;
                aa += 1.0 / (deg_w as f64).ln();
            }
        }

        let rw_prob = (visits[v] as f64) / total_step_samples;
        predictions.push(PredictedLink {
            rank: 0,
            source: cfg.source_node.clone(),
            target: graph[NodeIndex::new(v)].name.clone(),
            common_neighbors: cn,
            adamic_adar: aa,
            random_walk_prob: rw_prob,
        });
    }

    // Ranking 1: Adamic-Adar & Common Neighbors
    predictions.sort_by(|a, b| {
        b.adamic_adar
            .total_cmp(&a.adamic_adar)
            .then_with(|| b.common_neighbors.cmp(&a.common_neighbors))
            .then_with(|| b.random_walk_prob.total_cmp(&a.random_walk_prob))
            .then_with(|| a.target.cmp(&b.target))
    });

    for (i, item) in predictions.iter_mut().enumerate() {
        item.rank = i + 1;
    }

    // Ranking 2: Random Walk probability
    let mut rw_predictions = predictions.clone();
    rw_predictions.sort_by(|a, b| {
        b.random_walk_prob
            .total_cmp(&a.random_walk_prob)
            .then_with(|| b.adamic_adar.total_cmp(&a.adamic_adar))
            .then_with(|| a.target.cmp(&b.target))
    });

    for (i, item) in rw_predictions.iter_mut().enumerate() {
        item.rank = i + 1;
    }

    let candidate_count = predictions.len();
    Ok(LinkPredictionReport {
        source_node: cfg.source_node.clone(),
        walks_per_node: total_walks,
        max_steps: steps,
        candidate_count,
        predictions,
        rw_predictions,
    })
}

pub fn render_link_prediction_report(report: &LinkPredictionReport, top_n: usize) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "=== Link Prediction & Random Walk | source: {} | walks: {} | steps: {} ===",
        report.source_node, report.walks_per_node, report.max_steps
    );
    let _ = writeln!(
        out,
        "Unconnected Candidates: {} | Showing Top: {}",
        report.candidate_count,
        top_n.min(report.predictions.len())
    );

    let _ = writeln!(out, "\n--- Ranked by Adamic-Adar / Common Neighbors ---");
    let _ = writeln!(
        out,
        "{:<5} {:<26} {:>6} {:>12} {:>12}",
        "Rank", "Target", "CN", "AdamicAdar", "RW_Prob"
    );

    for p in report.predictions.iter().take(top_n) {
        let _ = writeln!(
            out,
            "{:<5} {:<26} {:>6} {:>12.6} {:>12.6}",
            p.rank, p.target, p.common_neighbors, p.adamic_adar, p.random_walk_prob
        );
    }

    let _ = writeln!(out, "\n--- Ranked by Random Walk Probability ---");
    let _ = writeln!(
        out,
        "{:<5} {:<26} {:>12} {:>6} {:>12}",
        "Rank", "Target", "RW_Prob", "CN", "AdamicAdar"
    );

    for p in report.rw_predictions.iter().take(top_n) {
        let _ = writeln!(
            out,
            "{:<5} {:<26} {:>12.6} {:>6} {:>12.6}",
            p.rank, p.target, p.random_walk_prob, p.common_neighbors, p.adamic_adar
        );
    }

    out
}

pub fn write_link_prediction_report_file<P: AsRef<Path>>(
    report: &LinkPredictionReport,
    top_n: usize,
    path: P,
) -> Result<(), LinkPredError> {
    let path_ref = path.as_ref();
    let text = render_link_prediction_report(report, top_n);
    fs::write(path_ref, text).map_err(|e| LinkPredError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })
}

pub fn write_link_prediction_chart<P: AsRef<Path>>(
    report: &LinkPredictionReport,
    top_n: usize,
    output_png: P,
) -> Result<(), LinkPredError> {
    let path_ref = output_png.as_ref();
    let items: Vec<(String, f64)> = report
        .predictions
        .iter()
        .take(top_n)
        .map(|p| {
            let short = p
                .target
                .replace("Guest_Device_", "G")
                .replace("Public_Web_Server", "PubWeb")
                .replace("File_Server", "FileSrv")
                .replace("AD_Server", "AD")
                .replace("DB_Server", "DB")
                .replace("SIEM_Log", "SIEM")
                .replace("VPN_ZTNA", "VPN");
            (short, p.adamic_adar)
        })
        .collect();

    let raw_max = items.iter().map(|(_, v)| *v).fold(0.0_f64, f64::max);
    let all_zero = raw_max <= 1e-12;
    let y_max = if all_zero { 1.0 } else { raw_max * 1.15 };
    let y_min = -(y_max * 0.12);

    let title = format!(
        "Top {} Predicted Links from {} (Adamic-Adar)",
        items.len(),
        report.source_node
    );

    let root = BitMapBackend::new(path_ref, (1280, 620)).into_drawing_area();
    root.fill(&WHITE).map_err(|e| LinkPredError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })?;

    let mut chart = ChartBuilder::on(&root)
        .caption(&title, ("sans-serif", 22).into_font())
        .margin(20)
        .x_label_area_size(30)
        .y_label_area_size(80)
        .build_cartesian_2d(0.0..(items.len().max(1) as f64), y_min..y_max)
        .map_err(|e| LinkPredError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    chart
        .configure_mesh()
        .y_desc("Adamic-Adar score")
        .y_label_formatter(&|y| {
            if *y < 0.0 {
                String::new()
            } else {
                format!("{y:.4}")
            }
        })
        .x_labels(0)
        .draw()
        .map_err(|e| LinkPredError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let bar_style = BLUE.mix(0.75).filled();

    chart
        .draw_series(items.iter().enumerate().map(|(i, (_, val))| {
            let x0 = i as f64 + 0.18;
            let x1 = i as f64 + 0.82;
            Rectangle::new([(x0, 0.0), (x1, *val)], bar_style)
        }))
        .map_err(|e| LinkPredError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let label_style = TextStyle::from(("sans-serif", 13).into_font()).color(&BLACK);

    chart
        .draw_series(items.iter().enumerate().map(|(i, (label, _))| {
            let center_x = i as f64 + 0.25;
            let label_y = y_min * 0.55;
            Text::new(label.clone(), (center_x, label_y), label_style.clone())
        }))
        .map_err(|e| LinkPredError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    if all_zero {
        let note_style = TextStyle::from(("sans-serif", 18).into_font())
            .color(&RGBColor(100, 100, 100));
        let mid_x = (items.len().max(1) as f64) * 0.32;
        let mid_y = y_max * 0.5;
        chart
            .draw_series(std::iter::once(Text::new(
                "All Adamic-Adar candidate scores = 0.0",
                (mid_x, mid_y),
                note_style,
            )))
            .map_err(|e| LinkPredError::FileWrite {
                path: path_ref.display().to_string(),
                message: e.to_string(),
            })?;
    }

    root.present().map_err(|e| LinkPredError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })?;

    Ok(())
}

pub fn write_random_walk_chart<P: AsRef<Path>>(
    report: &LinkPredictionReport,
    top_n: usize,
    output_png: P,
) -> Result<(), LinkPredError> {
    let path_ref = output_png.as_ref();
    let items: Vec<(String, f64)> = report
        .rw_predictions
        .iter()
        .take(top_n)
        .map(|p| {
            let short = p
                .target
                .replace("Guest_Device_", "G")
                .replace("Public_Web_Server", "PubWeb")
                .replace("File_Server", "FileSrv")
                .replace("AD_Server", "AD")
                .replace("DB_Server", "DB")
                .replace("SIEM_Log", "SIEM")
                .replace("VPN_ZTNA", "VPN");
            (short, p.random_walk_prob)
        })
        .collect();

    let raw_max = items.iter().map(|(_, v)| *v).fold(0.0_f64, f64::max);
    let all_zero = raw_max <= 1e-12;
    let y_max = if all_zero { 1.0 } else { raw_max * 1.15 };
    let y_min = -(y_max * 0.12);

    let title = format!(
        "Top {} Random Walk Reach from {} (steps={})",
        items.len(),
        report.source_node,
        report.max_steps
    );

    let root = BitMapBackend::new(path_ref, (1280, 620)).into_drawing_area();
    root.fill(&WHITE).map_err(|e| LinkPredError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })?;

    let mut chart = ChartBuilder::on(&root)
        .caption(&title, ("sans-serif", 22).into_font())
        .margin(20)
        .x_label_area_size(30)
        .y_label_area_size(80)
        .build_cartesian_2d(0.0..(items.len().max(1) as f64), y_min..y_max)
        .map_err(|e| LinkPredError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    chart
        .configure_mesh()
        .y_desc("Random walk probability")
        .y_label_formatter(&|y| {
            if *y < 0.0 {
                String::new()
            } else {
                format!("{y:.4}")
            }
        })
        .x_labels(0)
        .draw()
        .map_err(|e| LinkPredError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let bar_style = MAGENTA.mix(0.75).filled();

    chart
        .draw_series(items.iter().enumerate().map(|(i, (_, val))| {
            let x0 = i as f64 + 0.18;
            let x1 = i as f64 + 0.82;
            Rectangle::new([(x0, 0.0), (x1, *val)], bar_style)
        }))
        .map_err(|e| LinkPredError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let label_style = TextStyle::from(("sans-serif", 13).into_font()).color(&BLACK);

    chart
        .draw_series(items.iter().enumerate().map(|(i, (label, _))| {
            let center_x = i as f64 + 0.25;
            let label_y = y_min * 0.55;
            Text::new(label.clone(), (center_x, label_y), label_style.clone())
        }))
        .map_err(|e| LinkPredError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    root.present().map_err(|e| LinkPredError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })?;

    Ok(())
}