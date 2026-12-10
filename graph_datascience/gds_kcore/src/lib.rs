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
pub enum KCoreError {
    #[error("failed to read CSV '{path}': {message}")]
    CsvRead { path: String, message: String },
    #[error("failed to write file '{path}': {message}")]
    FileWrite { path: String, message: String },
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
pub enum KCoreWeightBy {
    Topological,
    FlowCount,
    TotalBytes,
    AttackCount,
}

#[derive(Debug, Clone, PartialEq)]
pub struct KCoreConfig {
    pub weight_by: KCoreWeightBy,
    /// Minimum edge weight threshold when `weight_by != Topological`.
    pub min_weight: f64,
}

impl Default for KCoreConfig {
    fn default() -> Self {
        Self {
            weight_by: KCoreWeightBy::Topological,
            min_weight: 1.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct NodeCoreness {
    pub rank: usize,
    pub node: String,
    pub coreness: usize,
    pub active_neighbors: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CoreShellSummary {
    pub k: usize,
    pub node_count: usize,
    pub sample_members: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct KCoreReport {
    pub weight_by: KCoreWeightBy,
    pub min_weight: f64,
    pub node_count: usize,
    pub max_coreness: usize,
    pub innermost_core_size: usize,
    pub core_levels: Vec<CoreShellSummary>,
    pub rankings: Vec<NodeCoreness>,
}

pub fn load_traffic_rows<P: AsRef<Path>>(path: P) -> Result<Vec<TrafficRow>, KCoreError> {
    let path_ref = path.as_ref();
    let mut reader = ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_path(path_ref)
        .map_err(|e| KCoreError::CsvRead {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let mut rows = Vec::new();
    for rec in reader.deserialize::<TrafficRow>() {
        let row = rec.map_err(|e| KCoreError::CsvRead {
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

fn edge_qualifies(w: &FlowEdge, cfg: &KCoreConfig) -> bool {
    match cfg.weight_by {
        KCoreWeightBy::Topological => true,
        KCoreWeightBy::FlowCount => (w.flow_count as f64) >= cfg.min_weight,
        KCoreWeightBy::TotalBytes => w.total_bytes >= cfg.min_weight,
        KCoreWeightBy::AttackCount => (w.attack_count as f64) >= cfg.min_weight,
    }
}

pub fn compute_kcore(
    graph: &DiGraph<NetworkNode, FlowEdge>,
    cfg: &KCoreConfig,
) -> KCoreReport {
    let n = graph.node_count();
    if n == 0 {
        return KCoreReport {
            weight_by: cfg.weight_by,
            min_weight: cfg.min_weight,
            node_count: 0,
            max_coreness: 0,
            innermost_core_size: 0,
            core_levels: Vec::new(),
            rankings: Vec::new(),
        };
    }

    // Simple undirected adjacency set for k-core peeling (no self-loops)
    let mut adj: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); n];
    for u in graph.node_indices() {
        let ui = u.index();
        for e in graph.edges_directed(u, Direction::Outgoing) {
            if edge_qualifies(e.weight(), cfg) {
                let vi = e.target().index();
                if ui != vi {
                    adj[ui].insert(vi);
                    adj[vi].insert(ui);
                }
            }
        }
    }

    let initial_deg: Vec<usize> = adj.iter().map(|s| s.len()).collect();
    let mut active: Vec<bool> = vec![true; n];
    let mut coreness = vec![0usize; n];
    let mut k = 0usize;

    loop {
        // Peel all active nodes with degree <= k
        let mut changed = true;
        while changed {
            changed = false;
            let to_remove: Vec<usize> = (0..n)
                .filter(|&u| {
                    if !active[u] {
                        return false;
                    }
                    let deg = adj[u].iter().filter(|&&nb| active[nb]).count();
                    deg <= k
                })
                .collect();

            if !to_remove.is_empty() {
                changed = true;
                for u in to_remove {
                    active[u] = false;
                    coreness[u] = k;
                }
            }
        }

        if active.iter().all(|&a| !a) {
            break;
        }
        k += 1;
    }

    let max_coreness = coreness.iter().copied().max().unwrap_or(0);

    // Group nodes by coreness value (descending k)
    let mut by_k: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for (idx, &c) in coreness.iter().enumerate() {
        by_k.entry(c)
            .or_default()
            .push(graph[NodeIndex::new(idx)].name.clone());
    }

    let mut core_levels = Vec::new();
    for (&level_k, names) in by_k.iter().rev() {
        let mut sorted = names.clone();
        sorted.sort();
        let count = sorted.len();
        sorted.truncate(5);
        core_levels.push(CoreShellSummary {
            k: level_k,
            node_count: count,
            sample_members: sorted,
        });
    }

    let innermost_core_size = core_levels
        .first()
        .map(|lvl| lvl.node_count)
        .unwrap_or(0);

    let mut rankings: Vec<NodeCoreness> = (0..n)
        .map(|idx| NodeCoreness {
            rank: 0,
            node: graph[NodeIndex::new(idx)].name.clone(),
            coreness: coreness[idx],
            active_neighbors: initial_deg[idx],
        })
        .collect();

    rankings.sort_by(|a, b| {
        b.coreness
            .cmp(&a.coreness)
            .then_with(|| b.active_neighbors.cmp(&a.active_neighbors))
            .then_with(|| a.node.cmp(&b.node))
    });

    for (i, item) in rankings.iter_mut().enumerate() {
        item.rank = i + 1;
    }

    KCoreReport {
        weight_by: cfg.weight_by,
        min_weight: cfg.min_weight,
        node_count: n,
        max_coreness,
        innermost_core_size,
        core_levels,
        rankings,
    }
}

pub fn render_kcore_report(report: &KCoreReport, top_n: usize) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "=== K-Core Decomposition | weight: {:?} | min_weight: {:.1} ===",
        report.weight_by, report.min_weight
    );
    let _ = writeln!(
        out,
        "Nodes: {} | Max Coreness: {} | Innermost Core Size: {}",
        report.node_count, report.max_coreness, report.innermost_core_size
    );
    let _ = writeln!(out, "\n--- Core Levels (Descending k) ---");
    let _ = writeln!(out, "{:<6} {:>8}  {:<40}", "k", "Nodes", "Sample Members");
    for lvl in &report.core_levels {
        let _ = writeln!(
            out,
            "{:<6} {:>8}  {:<40}",
            lvl.k,
            lvl.node_count,
            lvl.sample_members.join(", ")
        );
    }

    let _ = writeln!(
        out,
        "\n--- Top {} Nodes by Coreness ---",
        top_n.min(report.rankings.len())
    );
    let _ = writeln!(
        out,
        "{:<5} {:<28} {:>10} {:>10}",
        "Rank", "Node", "Coreness", "Neighbors"
    );
    for r in report.rankings.iter().take(top_n) {
        let _ = writeln!(
            out,
            "{:<5} {:<28} {:>10} {:>10}",
            r.rank, r.node, r.coreness, r.active_neighbors
        );
    }
    out
}

pub fn write_kcore_report_file<P: AsRef<Path>>(
    report: &KCoreReport,
    top_n: usize,
    path: P,
) -> Result<(), KCoreError> {
    let path_ref = path.as_ref();
    let text = render_kcore_report(report, top_n);
    fs::write(path_ref, text).map_err(|e| KCoreError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })
}

pub fn write_kcore_chart<P: AsRef<Path>>(
    report: &KCoreReport,
    top_n: usize,
    output_png: P,
) -> Result<(), KCoreError> {
    let path_ref = output_png.as_ref();
    let items: Vec<(String, usize)> = report
        .rankings
        .iter()
        .take(top_n)
        .map(|r| {
            let short = r
                .node
                .replace("Guest_Device_", "G")
                .replace("Public_Web_Server", "PubWeb")
                .replace("File_Server", "FileSrv")
                .replace("AD_Server", "AD")
                .replace("DB_Server", "DB")
                .replace("SIEM_Log", "SIEM")
                .replace("VPN_ZTNA", "VPN");
            (short, r.coreness)
        })
        .collect();

    let max_val = items.iter().map(|(_, c)| *c).max().unwrap_or(1).max(1) as f64;
    let y_max = max_val * 1.15;
    let y_min = -(y_max * 0.12);

    let title = format!(
        "Top {} Node Coreness ({:?}, max k={})",
        items.len(),
        report.weight_by,
        report.max_coreness
    );

    let root = BitMapBackend::new(path_ref, (1280, 620)).into_drawing_area();
    root.fill(&WHITE).map_err(|e| KCoreError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })?;

    let mut chart = ChartBuilder::on(&root)
        .caption(&title, ("sans-serif", 22).into_font())
        .margin(20)
        .x_label_area_size(30)
        .y_label_area_size(80)
        .build_cartesian_2d(0.0..(items.len().max(1) as f64), y_min..y_max)
        .map_err(|e| KCoreError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    chart
        .configure_mesh()
        .y_desc("Coreness (k)")
        .y_label_formatter(&|y| {
            if *y < 0.0 {
                String::new()
            } else {
                format!("{:.0}", y)
            }
        })
        .x_labels(0)
        .draw()
        .map_err(|e| KCoreError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let bar_style = MAGENTA.mix(0.75).filled();

    chart
        .draw_series(items.iter().enumerate().map(|(i, (_, val))| {
            let x0 = i as f64 + 0.18;
            let x1 = i as f64 + 0.82;
            Rectangle::new([(x0, 0.0), (x1, *val as f64)], bar_style)
        }))
        .map_err(|e| KCoreError::FileWrite {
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
        .map_err(|e| KCoreError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    root.present().map_err(|e| KCoreError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })?;

    Ok(())
}