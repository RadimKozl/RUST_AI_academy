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
pub enum PathMstError {
    #[error("failed to read CSV '{path}': {message}")]
    CsvRead { path: String, message: String },
    #[error("failed to write file '{path}': {message}")]
    FileWrite { path: String, message: String },
    #[error("node '{0}' not found in graph")]
    NodeNotFound(String),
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
pub enum PathWeightBy {
    Uniform,
    FlowCount,
    TotalBytes,
    AttackCount,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ShortestPathConfig {
    pub source: String,
    pub target: String,
    pub weight_by: PathWeightBy,
    pub undirected: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PathHop {
    pub from: String,
    pub to: String,
    pub cost: f64,
    pub flows: usize,
    pub attacks: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ShortestPathReport {
    pub source: String,
    pub target: String,
    pub weight_by: PathWeightBy,
    pub undirected: bool,
    pub reachable: bool,
    pub total_cost: Option<f64>,
    pub hops: Vec<PathHop>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MstEdgeSummary {
    pub rank: usize,
    pub u: String,
    pub v: String,
    pub cost: f64,
    pub flows: usize,
    pub attacks: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MstReport {
    pub weight_by: PathWeightBy,
    pub total_mst_cost: f64,
    pub edge_count: usize,
    pub edges: Vec<MstEdgeSummary>,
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

struct UnionFind {
    parent: Vec<usize>,
    rank: Vec<usize>,
}

impl UnionFind {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
            rank: vec![0; n],
        }
    }

    fn find(&mut self, x: usize) -> usize {
        if self.parent[x] != x {
            let root = self.find(self.parent[x]);
            self.parent[x] = root;
        }
        self.parent[x]
    }

    fn union(&mut self, a: usize, b: usize) -> bool {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra == rb {
            return false;
        }
        if self.rank[ra] < self.rank[rb] {
            self.parent[ra] = rb;
        } else if self.rank[ra] > self.rank[rb] {
            self.parent[rb] = ra;
        } else {
            self.parent[rb] = ra;
            self.rank[ra] += 1;
        }
        true
    }
}

pub fn load_traffic_rows<P: AsRef<Path>>(path: P) -> Result<Vec<TrafficRow>, PathMstError> {
    let path_ref = path.as_ref();
    let mut reader = ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_path(path_ref)
        .map_err(|e| PathMstError::CsvRead {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let mut rows = Vec::new();
    for rec in reader.deserialize::<TrafficRow>() {
        let row = rec.map_err(|e| PathMstError::CsvRead {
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

fn edge_cost(w: &FlowEdge, by: PathWeightBy) -> Option<f64> {
    match by {
        PathWeightBy::Uniform => Some(1.0),
        PathWeightBy::FlowCount => {
            if w.flow_count > 0 {
                Some(1.0 / (w.flow_count as f64))
            } else {
                None
            }
        }
        PathWeightBy::TotalBytes => {
            if w.total_bytes > 0.0 {
                Some(1.0 / w.total_bytes)
            } else {
                None
            }
        }
        PathWeightBy::AttackCount => {
            if w.attack_count > 0 {
                Some(1.0 / (w.attack_count as f64))
            } else {
                None
            }
        }
    }
}

fn find_node_index(graph: &DiGraph<NetworkNode, FlowEdge>, name: &str) -> Result<usize, PathMstError> {
    graph
        .node_indices()
        .find(|&idx| graph[idx].name == name)
        .map(|idx| idx.index())
        .ok_or_else(|| PathMstError::NodeNotFound(name.to_string()))
}

pub fn compute_shortest_path(
    graph: &DiGraph<NetworkNode, FlowEdge>,
    cfg: &ShortestPathConfig,
) -> Result<ShortestPathReport, PathMstError> {
    let src_i = find_node_index(graph, &cfg.source)?;
    let dst_i = find_node_index(graph, &cfg.target)?;
    let n = graph.node_count();

    // Adjacency list: (target_usize, cost, flows, attacks, from_name, to_name)
    let mut adj: Vec<Vec<(usize, f64, usize, usize, String, String)>> = vec![Vec::new(); n];
    for u in graph.node_indices() {
        let ui = u.index();
        let u_name = graph[u].name.clone();
        for e in graph.edges_directed(u, Direction::Outgoing) {
            if let Some(cost) = edge_cost(e.weight(), cfg.weight_by) {
                let vi = e.target().index();
                let v_name = graph[e.target()].name.clone();
                if ui != vi {
                    adj[ui].push((
                        vi,
                        cost,
                        e.weight().flow_count,
                        e.weight().attack_count,
                        u_name.clone(),
                        v_name.clone(),
                    ));
                    if cfg.undirected {
                        adj[vi].push((
                            ui,
                            cost,
                            e.weight().flow_count,
                            e.weight().attack_count,
                            v_name,
                            u_name.clone(),
                        ));
                    }
                }
            }
        }
    }

    let mut dist = vec![f64::INFINITY; n];
    let mut prev: Vec<Option<(usize, PathHop)>> = vec![None; n];
    let mut heap = BinaryHeap::new();

    dist[src_i] = 0.0;
    heap.push(State {
        cost: 0.0,
        node: src_i,
    });

    while let Some(State { cost: d, node: u }) = heap.pop() {
        if d > dist[u] {
            continue;
        }
        if u == dst_i {
            break;
        }
        for (v, w_cost, flows, attacks, from_n, to_n) in &adj[u] {
            let next_d = d + *w_cost;
            if next_d < dist[*v] {
                dist[*v] = next_d;
                prev[*v] = Some((
                    u,
                    PathHop {
                        from: from_n.clone(),
                        to: to_n.clone(),
                        cost: *w_cost,
                        flows: *flows,
                        attacks: *attacks,
                    },
                ));
                heap.push(State {
                    cost: next_d,
                    node: *v,
                });
            }
        }
    }

    if !dist[dst_i].is_finite() {
        return Ok(ShortestPathReport {
            source: cfg.source.clone(),
            target: cfg.target.clone(),
            weight_by: cfg.weight_by,
            undirected: cfg.undirected,
            reachable: false,
            total_cost: None,
            hops: Vec::new(),
        });
    }

    let mut hops = Vec::new();
    let mut cur = dst_i;
    while cur != src_i {
        if let Some((parent_u, hop)) = prev[cur].take() {
            hops.push(hop);
            cur = parent_u;
        } else {
            break;
        }
    }
    hops.reverse();

    Ok(ShortestPathReport {
        source: cfg.source.clone(),
        target: cfg.target.clone(),
        weight_by: cfg.weight_by,
        undirected: cfg.undirected,
        reachable: true,
        total_cost: Some(dist[dst_i]),
        hops,
    })
}

pub fn compute_minimum_spanning_tree(
    graph: &DiGraph<NetworkNode, FlowEdge>,
    weight_by: PathWeightBy,
) -> Result<MstReport, PathMstError> {
    let n = graph.node_count();
    let mut candidate_edges: Vec<(f64, usize, usize, usize, usize, String, String)> = Vec::new();

    for u in graph.node_indices() {
        let ui = u.index();
        let u_name = graph[u].name.clone();
        for e in graph.edges_directed(u, Direction::Outgoing) {
            if let Some(cost) = edge_cost(e.weight(), weight_by) {
                let vi = e.target().index();
                if ui != vi {
                    let v_name = graph[e.target()].name.clone();
                    candidate_edges.push((
                        cost,
                        ui,
                        vi,
                        e.weight().flow_count,
                        e.weight().attack_count,
                        u_name.clone(),
                        v_name,
                    ));
                }
            }
        }
    }

    candidate_edges.sort_by(|a, b| {
        a.0.total_cmp(&b.0)
            .then_with(|| a.5.cmp(&b.5))
            .then_with(|| a.6.cmp(&b.6))
    });

    let mut uf = UnionFind::new(n);
    let mut mst_edges = Vec::new();
    let mut total_cost = 0.0;

    for (cost, ui, vi, flows, attacks, u_name, v_name) in candidate_edges {
        if uf.union(ui, vi) {
            total_cost += cost;
            mst_edges.push(MstEdgeSummary {
                rank: mst_edges.len() + 1,
                u: u_name,
                v: v_name,
                cost,
                flows,
                attacks,
            });
        }
    }

    let edge_count = mst_edges.len();
    Ok(MstReport {
        weight_by,
        total_mst_cost: total_cost,
        edge_count,
        edges: mst_edges,
    })
}

pub fn render_shortest_path_report(report: &ShortestPathReport) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "=== Shortest Path | {} -> {} | weight: {:?} | undirected: {} ===",
        report.source, report.target, report.weight_by, report.undirected
    );
    if !report.reachable {
        let _ = writeln!(out, "Status: UNREACHABLE");
        return out;
    }
    let _ = writeln!(
        out,
        "Status: REACHABLE | Hops: {} | TotalCost: {:.6}",
        report.hops.len(),
        report.total_cost.unwrap_or(0.0)
    );
    for (idx, h) in report.hops.iter().enumerate() {
        let _ = writeln!(
            out,
            "  {}. {} -> {}  (cost={:.6}, flows={}, attacks={})",
            idx + 1,
            h.from,
            h.to,
            h.cost,
            h.flows,
            h.attacks
        );
    }
    out
}

pub fn render_mst_report(report: &MstReport, top_n: usize) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "=== Minimum Spanning Tree (Kruskal) | weight: {:?} ===",
        report.weight_by
    );
    let _ = writeln!(
        out,
        "MST Edges: {} | Total Cost: {:.6} | Showing Top: {}",
        report.edge_count,
        report.total_mst_cost,
        top_n.min(report.edges.len())
    );
    let _ = writeln!(
        out,
        "{:<5} {:<22} {:<22} {:>12} {:>8} {:>8}",
        "Rank", "Node U", "Node V", "Cost", "Flows", "Attacks"
    );
    for e in report.edges.iter().take(top_n) {
        let _ = writeln!(
            out,
            "{:<5} {:<22} {:<22} {:>12.6} {:>8} {:>8}",
            e.rank, e.u, e.v, e.cost, e.flows, e.attacks
        );
    }
    out
}

pub fn write_report_file<P: AsRef<Path>>(content: &str, path: P) -> Result<(), PathMstError> {
    let path_ref = path.as_ref();
    fs::write(path_ref, content).map_err(|e| PathMstError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })
}

pub fn write_mst_chart<P: AsRef<Path>>(
    report: &MstReport,
    top_n: usize,
    output_png: P,
) -> Result<(), PathMstError> {
    let path_ref = output_png.as_ref();
    let items: Vec<(String, f64)> = report
        .edges
        .iter()
        .take(top_n)
        .map(|e| {
            let short_u = e
                .u
                .replace("Guest_Device_", "G")
                .replace("Public_Web_Server", "PubWeb")
                .replace("File_Server", "FileSrv")
                .replace("AD_Server", "AD")
                .replace("DB_Server", "DB")
                .replace("SIEM_Log", "SIEM")
                .replace("VPN_ZTNA", "VPN");
            let short_v = e
                .v
                .replace("Guest_Device_", "G")
                .replace("Public_Web_Server", "PubWeb")
                .replace("File_Server", "FileSrv")
                .replace("AD_Server", "AD")
                .replace("DB_Server", "DB")
                .replace("SIEM_Log", "SIEM")
                .replace("VPN_ZTNA", "VPN");
            (format!("{short_u}-{short_v}"), e.cost)
        })
        .collect();

    let raw_max = items.iter().map(|(_, c)| *c).fold(0.0_f64, f64::max);
    let all_zero = raw_max <= 1e-12;
    let y_max = if all_zero { 1.0 } else { raw_max * 1.15 };
    let y_min = -(y_max * 0.12);

    let title = format!(
        "Top {} Lowest-Cost MST Edges ({:?}, Total={:.4})",
        items.len(),
        report.weight_by,
        report.total_mst_cost
    );

    let root = BitMapBackend::new(path_ref, (1280, 620)).into_drawing_area();
    root.fill(&WHITE).map_err(|e| PathMstError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })?;

    let mut chart = ChartBuilder::on(&root)
        .caption(&title, ("sans-serif", 22).into_font())
        .margin(20)
        .x_label_area_size(30)
        .y_label_area_size(80)
        .build_cartesian_2d(0.0..(items.len().max(1) as f64), y_min..y_max)
        .map_err(|e| PathMstError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    chart
        .configure_mesh()
        .y_desc("Edge cost")
        .y_label_formatter(&|y| {
            if *y < 0.0 {
                String::new()
            } else {
                format!("{y:.4}")
            }
        })
        .x_labels(0)
        .draw()
        .map_err(|e| PathMstError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let bar_style = BLUE.mix(0.78).filled();

    chart
        .draw_series(items.iter().enumerate().map(|(i, (_, cost))| {
            let x0 = i as f64 + 0.18;
            let x1 = i as f64 + 0.82;
            Rectangle::new([(x0, 0.0), (x1, *cost)], bar_style)
        }))
        .map_err(|e| PathMstError::FileWrite {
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
        .map_err(|e| PathMstError::FileWrite {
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
                "All selected MST edge costs = 0.0",
                (mid_x, mid_y),
                note_style,
            )))
            .map_err(|e| PathMstError::FileWrite {
                path: path_ref.display().to_string(),
                message: e.to_string(),
            })?;
    }

    root.present().map_err(|e| PathMstError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })?;

    Ok(())
}