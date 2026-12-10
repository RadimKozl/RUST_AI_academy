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
pub enum TriangleError {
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
pub enum TriangleWeightBy {
    Topological,
    FlowCount,
    TotalBytes,
    AttackCount,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TriangleConfig {
    pub weight_by: TriangleWeightBy,
    /// Minimum edge weight threshold when `weight_by != Topological`.
    pub min_weight: f64,
}

impl Default for TriangleConfig {
    fn default() -> Self {
        Self {
            weight_by: TriangleWeightBy::Topological,
            min_weight: 1.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct NodeTriangleScore {
    pub rank: usize,
    pub node: String,
    pub triangles: usize,
    pub degree: usize,
    pub possible_triangles: usize,
    pub clustering_coeff: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TriangleReport {
    pub weight_by: TriangleWeightBy,
    pub min_weight: f64,
    pub node_count: usize,
    pub total_triangles: usize,
    pub average_clustering: f64,
    pub global_transitivity: f64,
    pub rankings: Vec<NodeTriangleScore>,
}

pub fn load_traffic_rows<P: AsRef<Path>>(path: P) -> Result<Vec<TrafficRow>, TriangleError> {
    let path_ref = path.as_ref();
    let mut reader = ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_path(path_ref)
        .map_err(|e| TriangleError::CsvRead {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let mut rows = Vec::new();
    for rec in reader.deserialize::<TrafficRow>() {
        let row = rec.map_err(|e| TriangleError::CsvRead {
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

fn edge_qualifies(w: &FlowEdge, cfg: &TriangleConfig) -> bool {
    match cfg.weight_by {
        TriangleWeightBy::Topological => true,
        TriangleWeightBy::FlowCount => (w.flow_count as f64) >= cfg.min_weight,
        TriangleWeightBy::TotalBytes => w.total_bytes >= cfg.min_weight,
        TriangleWeightBy::AttackCount => (w.attack_count as f64) >= cfg.min_weight,
    }
}

pub fn compute_triangles(
    graph: &DiGraph<NetworkNode, FlowEdge>,
    cfg: &TriangleConfig,
) -> TriangleReport {
    let n = graph.node_count();
    if n == 0 {
        return TriangleReport {
            weight_by: cfg.weight_by,
            min_weight: cfg.min_weight,
            node_count: 0,
            total_triangles: 0,
            average_clustering: 0.0,
            global_transitivity: 0.0,
            rankings: Vec::new(),
        };
    }

    // Build simple undirected adjacency list (sorted Vec<usize> for fast intersection)
    let mut adj_sets: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); n];
    for u in graph.node_indices() {
        let ui = u.index();
        for e in graph.edges_directed(u, Direction::Outgoing) {
            if edge_qualifies(e.weight(), cfg) {
                let vi = e.target().index();
                if ui != vi {
                    adj_sets[ui].insert(vi);
                    adj_sets[vi].insert(ui);
                }
            }
        }
    }

    let adj: Vec<Vec<usize>> = adj_sets
        .into_iter()
        .map(|s| s.into_iter().collect())
        .collect();

    let mut node_triangles = vec![0usize; n];
    let mut total_triples = 0usize;

    // Count triangles via forward neighbor intersection (u < v < w)
    for u in 0..n {
        let deg = adj[u].len();
        if deg >= 2 {
            total_triples += deg * (deg - 1) / 2;
        }
        for &v in &adj[u] {
            if v <= u {
                continue;
            }
            // Intersect adj[u] and adj[v] for w > v
            let nu = &adj[u];
            let nv = &adj[v];
            let mut i = nu.partition_point(|&x| x <= v);
            let mut j = nv.partition_point(|&x| x <= v);
            while i < nu.len() && j < nv.len() {
                if nu[i] == nv[j] {
                    let w = nu[i];
                    node_triangles[u] += 1;
                    node_triangles[v] += 1;
                    node_triangles[w] += 1;
                    i += 1;
                    j += 1;
                } else if nu[i] < nv[j] {
                    i += 1;
                } else {
                    j += 1;
                }
            }
        }
    }

    let sum_node_triangles: usize = node_triangles.iter().sum();
    let total_triangles = sum_node_triangles / 3;
    let global_transitivity = if total_triples > 0 {
        (3 * total_triangles) as f64 / (total_triples as f64)
    } else {
        0.0
    };

    let mut sum_local_cc = 0.0;
    let mut rankings: Vec<NodeTriangleScore> = (0..n)
        .map(|u| {
            let deg = adj[u].len();
            let possible = if deg >= 2 { deg * (deg - 1) / 2 } else { 0 };
            let tri = node_triangles[u];
            let cc = if possible > 0 {
                (tri as f64) / (possible as f64)
            } else {
                0.0
            };
            sum_local_cc += cc;
            NodeTriangleScore {
                rank: 0,
                node: graph[NodeIndex::new(u)].name.clone(),
                triangles: tri,
                degree: deg,
                possible_triangles: possible,
                clustering_coeff: cc,
            }
        })
        .collect();

    let average_clustering = sum_local_cc / (n as f64);

    rankings.sort_by(|a, b| {
        b.triangles
            .cmp(&a.triangles)
            .then_with(|| b.clustering_coeff.total_cmp(&a.clustering_coeff))
            .then_with(|| a.node.cmp(&b.node))
    });

    for (idx, item) in rankings.iter_mut().enumerate() {
        item.rank = idx + 1;
    }

    TriangleReport {
        weight_by: cfg.weight_by,
        min_weight: cfg.min_weight,
        node_count: n,
        total_triangles,
        average_clustering,
        global_transitivity,
        rankings,
    }
}

pub fn render_triangle_report(report: &TriangleReport, top_n: usize) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "=== Triangle Counting & Clustering | weight: {:?} | min_weight: {:.1} ===",
        report.weight_by, report.min_weight
    );
    let _ = writeln!(
        out,
        "Nodes: {} | Total Triangles: {} | Avg Local CC: {:.6} | Global Transitivity: {:.6}",
        report.node_count,
        report.total_triangles,
        report.average_clustering,
        report.global_transitivity
    );
    let _ = writeln!(
        out,
        "{:<5} {:<28} {:>10} {:>8} {:>10} {:>12}",
        "Rank", "Node", "Triangles", "Degree", "Possible", "LocalCC"
    );

    for r in report.rankings.iter().take(top_n) {
        let _ = writeln!(
            out,
            "{:<5} {:<28} {:>10} {:>8} {:>10} {:>12.6}",
            r.rank, r.node, r.triangles, r.degree, r.possible_triangles, r.clustering_coeff
        );
    }

    out
}

pub fn write_triangle_report_file<P: AsRef<Path>>(
    report: &TriangleReport,
    top_n: usize,
    path: P,
) -> Result<(), TriangleError> {
    let path_ref = path.as_ref();
    let text = render_triangle_report(report, top_n);
    fs::write(path_ref, text).map_err(|e| TriangleError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })
}

pub fn write_triangle_chart<P: AsRef<Path>>(
    report: &TriangleReport,
    top_n: usize,
    output_png: P,
) -> Result<(), TriangleError> {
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
            (short, r.triangles)
        })
        .collect();

    let max_val = items.iter().map(|(_, t)| *t).max().unwrap_or(1).max(1) as f64;
    let y_max = max_val * 1.15;
    let y_min = -(y_max * 0.12);

    let title = format!(
        "Top {} Node Triangle Counts ({:?}, Total={})",
        items.len(),
        report.weight_by,
        report.total_triangles
    );

    let root = BitMapBackend::new(path_ref, (1280, 620)).into_drawing_area();
    root.fill(&WHITE).map_err(|e| TriangleError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })?;

    let mut chart = ChartBuilder::on(&root)
        .caption(&title, ("sans-serif", 22).into_font())
        .margin(20)
        .x_label_area_size(30)
        .y_label_area_size(80)
        .build_cartesian_2d(0.0..(items.len().max(1) as f64), y_min..y_max)
        .map_err(|e| TriangleError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    chart
        .configure_mesh()
        .y_desc("Triangle count")
        .y_label_formatter(&|y| {
            if *y < 0.0 {
                String::new()
            } else {
                format!("{:.0}", y)
            }
        })
        .x_labels(0)
        .draw()
        .map_err(|e| TriangleError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let bar_style = GREEN.mix(0.75).filled();

    chart
        .draw_series(items.iter().enumerate().map(|(i, (_, val))| {
            let x0 = i as f64 + 0.18;
            let x1 = i as f64 + 0.82;
            Rectangle::new([(x0, 0.0), (x1, *val as f64)], bar_style)
        }))
        .map_err(|e| TriangleError::FileWrite {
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
        .map_err(|e| TriangleError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    root.present().map_err(|e| TriangleError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })?;

    Ok(())
}