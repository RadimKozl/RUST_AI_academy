use csv::ReaderBuilder;
use petgraph::Direction;
use petgraph::graph::{DiGraph, NodeIndex};
use petgraph::visit::EdgeRef;
use plotters::prelude::*;
use serde::Deserialize;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ProximityError {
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
pub enum ProximityWeightBy {
    Uniform,
    FlowCount,
    TotalBytes,
    AttackCount,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProximityConfig {
    pub weight_by: ProximityWeightBy,
    pub undirected: bool,
}

impl Default for ProximityConfig {
    fn default() -> Self {
        Self {
            weight_by: ProximityWeightBy::Uniform,
            undirected: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct NodeProximityScore {
    pub rank: usize,
    pub node: String,
    pub closeness: f64,
    pub harmonic: f64,
    pub reachable_nodes: usize,
    pub avg_distance: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProximityReport {
    pub weight_by: ProximityWeightBy,
    pub undirected: bool,
    pub node_count: usize,
    pub rankings: Vec<NodeProximityScore>,
}

#[derive(Debug, Clone, Copy)]
struct State {
    cost: f64,
    node: usize,
}

impl PartialEq for State {
    fn eq(&self, other: &Self) -> bool {
        self.cost.total_cmp(&other.cost) == Ordering::Equal && self.node == other.node
    }
}

impl Eq for State {}

impl PartialOrd for State {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for State {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .cost
            .total_cmp(&self.cost)
            .then_with(|| self.node.cmp(&other.node))
    }
}

pub fn load_traffic_rows<P: AsRef<Path>>(path: P) -> Result<Vec<TrafficRow>, ProximityError> {
    let path_ref = path.as_ref();
    let mut reader = ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_path(path_ref)
        .map_err(|e| ProximityError::CsvRead {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let mut rows = Vec::new();
    for rec in reader.deserialize::<TrafficRow>() {
        let row = rec.map_err(|e| ProximityError::CsvRead {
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

fn edge_cost(w: &FlowEdge, by: ProximityWeightBy) -> Option<f64> {
    match by {
        ProximityWeightBy::Uniform => Some(1.0),
        ProximityWeightBy::FlowCount => {
            if w.flow_count > 0 {
                Some(1.0 / (w.flow_count as f64))
            } else {
                None
            }
        }
        ProximityWeightBy::TotalBytes => {
            if w.total_bytes > 0.0 {
                Some(1.0 / w.total_bytes)
            } else {
                None
            }
        }
        ProximityWeightBy::AttackCount => {
            if w.attack_count > 0 {
                Some(1.0 / (w.attack_count as f64))
            } else {
                None
            }
        }
    }
}

pub fn compute_closeness_harmonic(
    graph: &DiGraph<NetworkNode, FlowEdge>,
    cfg: &ProximityConfig,
) -> ProximityReport {
    let n = graph.node_count();
    if n <= 1 {
        let rankings = graph
            .node_indices()
            .enumerate()
            .map(|(i, idx)| NodeProximityScore {
                rank: i + 1,
                node: graph[idx].name.clone(),
                closeness: 0.0,
                harmonic: 0.0,
                reachable_nodes: 0,
                avg_distance: None,
            })
            .collect();
        return ProximityReport {
            weight_by: cfg.weight_by,
            undirected: cfg.undirected,
            node_count: n,
            rankings,
        };
    }

    let mut adj: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n];
    for u in graph.node_indices() {
        let ui = u.index();
        for e in graph.edges_directed(u, Direction::Outgoing) {
            if let Some(cost) = edge_cost(e.weight(), cfg.weight_by) {
                let vi = e.target().index();
                if ui != vi {
                    adj[ui].push((vi, cost));
                    if cfg.undirected {
                        adj[vi].push((ui, cost));
                    }
                }
            }
        }
    }

    let denom = (n - 1) as f64;
    let mut scores = Vec::with_capacity(n);

    for src in 0..n {
        let mut dist = vec![f64::INFINITY; n];
        let mut heap = BinaryHeap::new();
        dist[src] = 0.0;
        heap.push(State {
            cost: 0.0,
            node: src,
        });

        while let Some(State { cost: d, node: u }) = heap.pop() {
            if d > dist[u] {
                continue;
            }
            for &(v, w_cost) in &adj[u] {
                let next_d = d + w_cost;
                if next_d < dist[v] {
                    dist[v] = next_d;
                    heap.push(State {
                        cost: next_d,
                        node: v,
                    });
                }
            }
        }

        let mut reachable_count = 0usize;
        let mut sum_dist = 0.0;
        let mut sum_inv_dist = 0.0;

        for (v, &d) in dist.iter().enumerate() {
            if v == src {
                continue;
            }
            if d.is_finite() && d > 0.0 {
                reachable_count += 1;
                sum_dist += d;
                sum_inv_dist += 1.0 / d;
            }
        }

        let r_frac = (reachable_count as f64) / denom;
        let closeness = if reachable_count > 0 && sum_dist > 0.0 {
            r_frac * ((reachable_count as f64) / sum_dist)
        } else {
            0.0
        };
        let harmonic = sum_inv_dist / denom;
        let avg_distance = if reachable_count > 0 {
            Some(sum_dist / (reachable_count as f64))
        } else {
            None
        };

        scores.push(NodeProximityScore {
            rank: 0,
            node: graph[NodeIndex::new(src)].name.clone(),
            closeness,
            harmonic,
            reachable_nodes: reachable_count,
            avg_distance,
        });
    }

    scores.sort_by(|a, b| {
        b.harmonic
            .total_cmp(&a.harmonic)
            .then_with(|| b.closeness.total_cmp(&a.closeness))
            .then_with(|| a.node.cmp(&b.node))
    });

    for (idx, item) in scores.iter_mut().enumerate() {
        item.rank = idx + 1;
    }

    ProximityReport {
        weight_by: cfg.weight_by,
        undirected: cfg.undirected,
        node_count: n,
        rankings: scores,
    }
}

pub fn render_proximity_report(report: &ProximityReport, top_n: usize) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "=== Closeness & Harmonic Centrality | weight: {:?} | undirected: {} ===",
        report.weight_by, report.undirected
    );
    let _ = writeln!(
        out,
        "Nodes: {} | Showing Top: {}",
        report.node_count,
        top_n.min(report.rankings.len())
    );
    let _ = writeln!(
        out,
        "{:<5} {:<28} {:>10} {:>10} {:>10} {:>12}",
        "Rank", "Node", "Harmonic", "Closeness", "Reachable", "AvgDist"
    );

    for r in report.rankings.iter().take(top_n) {
        let avg_str = r
            .avg_distance
            .map(|d| format!("{d:.6}"))
            .unwrap_or_else(|| "N/A".to_string());
        let _ = writeln!(
            out,
            "{:<5} {:<28} {:>10.6} {:>10.6} {:>10} {:>12}",
            r.rank, r.node, r.harmonic, r.closeness, r.reachable_nodes, avg_str
        );
    }

    out
}

pub fn write_proximity_report_file<P: AsRef<Path>>(
    report: &ProximityReport,
    top_n: usize,
    path: P,
) -> Result<(), ProximityError> {
    let path_ref = path.as_ref();
    let text = render_proximity_report(report, top_n);
    fs::write(path_ref, text).map_err(|e| ProximityError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })
}

pub fn write_proximity_chart<P: AsRef<Path>>(
    report: &ProximityReport,
    top_n: usize,
    output_png: P,
) -> Result<(), ProximityError> {
    let path_ref = output_png.as_ref();
    let items: Vec<(String, f64)> = report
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
            (short, r.harmonic)
        })
        .collect();

    let raw_max = items.iter().map(|(_, v)| *v).fold(0.0_f64, f64::max);
    let all_zero = raw_max <= 1e-12;
    let y_max = if all_zero { 1.0 } else { raw_max * 1.15 };
    let y_min = -(y_max * 0.12);

    let title = format!(
        "Top {} Harmonic Centrality ({:?}, undirected={})",
        items.len(),
        report.weight_by,
        report.undirected
    );

    let root = BitMapBackend::new(path_ref, (1280, 620)).into_drawing_area();
    root.fill(&WHITE).map_err(|e| ProximityError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })?;

    let mut chart = ChartBuilder::on(&root)
        .caption(&title, ("sans-serif", 22).into_font())
        .margin(20)
        .x_label_area_size(30)
        .y_label_area_size(80)
        .build_cartesian_2d(0.0..(items.len().max(1) as f64), y_min..y_max)
        .map_err(|e| ProximityError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    chart
        .configure_mesh()
        .y_desc("Harmonic centrality")
        .y_label_formatter(&|y| {
            if *y < 0.0 {
                String::new()
            } else {
                format!("{y:.4}")
            }
        })
        .x_labels(0)
        .draw()
        .map_err(|e| ProximityError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let bar_style = BLUE.mix(0.78).filled();

    chart
        .draw_series(items.iter().enumerate().map(|(i, (_, val))| {
            let x0 = i as f64 + 0.18;
            let x1 = i as f64 + 0.82;
            Rectangle::new([(x0, 0.0), (x1, *val)], bar_style)
        }))
        .map_err(|e| ProximityError::FileWrite {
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
        .map_err(|e| ProximityError::FileWrite {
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
                "All harmonic centrality scores = 0.0",
                (mid_x, mid_y),
                note_style,
            )))
            .map_err(|e| ProximityError::FileWrite {
                path: path_ref.display().to_string(),
                message: e.to_string(),
            })?;
    }

    root.present().map_err(|e| ProximityError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })?;

    Ok(())
}