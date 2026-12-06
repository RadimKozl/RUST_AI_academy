use csv::ReaderBuilder;
use petgraph::Direction;
use petgraph::graph::{DiGraph, NodeIndex};
use petgraph::visit::EdgeRef;
use plotters::prelude::*;
use serde::Deserialize;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, VecDeque};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum BetweennessError {
    #[error("failed to read CSV '{path}': {message}")]
    CsvRead { path: String, message: String },
    #[error("failed to write file '{path}': {message}")]
    FileWrite { path: String, message: String },
    #[error("invalid betweenness config: {0}")]
    InvalidConfig(String),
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
pub enum BetweennessWeightBy {
    /// Unweighted hop count (every edge has cost 1.0).
    Uniform,
    /// Stronger flow count acts as a lower-cost / preferred path (cost = 1.0 / flow_count).
    FlowCount,
    /// Higher total bytes acts as a lower-cost / preferred path (cost = 1.0 / total_bytes).
    TotalBytes,
    /// Higher attack count acts as a lower-cost / preferred path (cost = 1.0 / attack_count).
    AttackCount,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BetweennessConfig {
    pub weight_by: BetweennessWeightBy,
    /// Normalize scores to [0.0, 1.0] for directed graphs using 1 / ((N - 1)(N - 2)).
    pub normalize: bool,
    /// Whether to treat edges as undirected during shortest-path traversal.
    pub undirected: bool,
}

impl Default for BetweennessConfig {
    fn default() -> Self {
        Self {
            weight_by: BetweennessWeightBy::Uniform,
            normalize: true,
            undirected: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct NodeBetweennessSummary {
    pub rank: usize,
    pub node: String,
    pub score: f64,
    pub raw_score: f64,
    pub in_flows: usize,
    pub out_flows: usize,
    pub in_attacks: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BetweennessReport {
    pub weight_by: BetweennessWeightBy,
    pub normalize: bool,
    pub undirected: bool,
    pub node_count: usize,
    pub rankings: Vec<NodeBetweennessSummary>,
}

#[derive(Debug, Clone, Copy)]
struct HeapState {
    cost: f64,
    node: usize,
}

impl PartialEq for HeapState {
    fn eq(&self, other: &Self) -> bool {
        self.cost.total_cmp(&other.cost) == Ordering::Equal && self.node == other.node
    }
}

impl Eq for HeapState {}

impl PartialOrd for HeapState {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for HeapState {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .cost
            .total_cmp(&self.cost)
            .then_with(|| self.node.cmp(&other.node))
    }
}

pub fn load_traffic_rows<P: AsRef<Path>>(path: P) -> Result<Vec<TrafficRow>, BetweennessError> {
    let path_ref = path.as_ref();
    let mut reader = ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_path(path_ref)
        .map_err(|e| BetweennessError::CsvRead {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let mut rows = Vec::new();
    for rec in reader.deserialize::<TrafficRow>() {
        let row = rec.map_err(|e| BetweennessError::CsvRead {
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

fn edge_path_cost(w: &FlowEdge, by: BetweennessWeightBy) -> Option<f64> {
    match by {
        BetweennessWeightBy::Uniform => Some(1.0),
        BetweennessWeightBy::FlowCount => {
            if w.flow_count > 0 {
                Some(1.0 / (w.flow_count as f64))
            } else {
                None
            }
        }
        BetweennessWeightBy::TotalBytes => {
            if w.total_bytes > 0.0 {
                Some(1.0 / w.total_bytes)
            } else {
                None
            }
        }
        BetweennessWeightBy::AttackCount => {
            if w.attack_count > 0 {
                Some(1.0 / (w.attack_count as f64))
            } else {
                None
            }
        }
    }
}

pub fn compute_betweenness(
    graph: &DiGraph<NetworkNode, FlowEdge>,
    cfg: &BetweennessConfig,
) -> Result<BetweennessReport, BetweennessError> {
    let n = graph.node_count();
    if n == 0 {
        return Ok(BetweennessReport {
            weight_by: cfg.weight_by,
            normalize: cfg.normalize,
            undirected: cfg.undirected,
            node_count: 0,
            rankings: Vec::new(),
        });
    }

    // Build adjacency list of (target_node_usize, positive_cost)
    let mut adj: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n];
    for u in graph.node_indices() {
        let ui = u.index();
        for e in graph.edges_directed(u, Direction::Outgoing) {
            if let Some(cost) = edge_path_cost(e.weight(), cfg.weight_by) {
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

    let mut cb = vec![0.0_f64; n];
    let is_unweighted = matches!(cfg.weight_by, BetweennessWeightBy::Uniform);

    for s in 0..n {
        let mut stack: Vec<usize> = Vec::with_capacity(n);
        let mut predecessors: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut sigma = vec![0.0_f64; n];
        sigma[s] = 1.0;

        if is_unweighted {
            let mut dist = vec![-1_i64; n];
            dist[s] = 0;
            let mut queue = VecDeque::new();
            queue.push_back(s);

            while let Some(v) = queue.pop_front() {
                stack.push(v);
                let dv = dist[v];
                let sigma_v = sigma[v];
                for &(w, _) in &adj[v] {
                    if dist[w] < 0 {
                        dist[w] = dv + 1;
                        queue.push_back(w);
                    }
                    if dist[w] == dv + 1 {
                        sigma[w] += sigma_v;
                        predecessors[w].push(v);
                    }
                }
            }
        } else {
            let mut dist = vec![f64::INFINITY; n];
            dist[s] = 0.0;
            let mut heap = BinaryHeap::new();
            heap.push(HeapState { cost: 0.0, node: s });

            while let Some(HeapState { cost: dv, node: v }) = heap.pop() {
                if dv > dist[v] + 1e-12 {
                    continue;
                }
                stack.push(v);
                let sigma_v = sigma[v];
                for &(w, edge_cost) in &adj[v] {
                    let alt = dv + edge_cost;
                    if alt + 1e-12 < dist[w] {
                        dist[w] = alt;
                        sigma[w] = sigma_v;
                        predecessors[w].clear();
                        predecessors[w].push(v);
                        heap.push(HeapState { cost: alt, node: w });
                    } else if (alt - dist[w]).abs() <= 1e-12 {
                        sigma[w] += sigma_v;
                        predecessors[w].push(v);
                    }
                }
            }
        }

        let mut delta = vec![0.0_f64; n];
        while let Some(w) = stack.pop() {
            let sigma_w = sigma[w];
            if sigma_w > 0.0 {
                for &v in &predecessors[w] {
                    let coeff = (sigma[v] / sigma_w) * (1.0 + delta[w]);
                    delta[v] += coeff;
                }
            }
            if w != s {
                cb[w] += delta[w];
            }
        }
    }

    // For undirected graphs each unordered pair {s, t} is visited twice in Brandes loop.
    if cfg.undirected {
        for val in &mut cb {
            *val *= 0.5;
        }
    }

    let norm_factor = if cfg.normalize && n > 2 {
        let pairs = ((n - 1) * (n - 2)) as f64;
        if cfg.undirected {
            1.0 / (pairs * 0.5)
        } else {
            1.0 / pairs
        }
    } else {
        1.0
    };

    let mut summaries: Vec<NodeBetweennessSummary> = graph
        .node_indices()
        .map(|idx| {
            let in_edges: Vec<_> = graph.edges_directed(idx, Direction::Incoming).collect();
            let out_edges: Vec<_> = graph.edges_directed(idx, Direction::Outgoing).collect();
            let raw = cb[idx.index()];
            let score = if cfg.normalize { raw * norm_factor } else { raw };
            NodeBetweennessSummary {
                rank: 0,
                node: graph[idx].name.clone(),
                score,
                raw_score: raw,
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

    Ok(BetweennessReport {
        weight_by: cfg.weight_by,
        normalize: cfg.normalize,
        undirected: cfg.undirected,
        node_count: n,
        rankings: summaries,
    })
}

pub fn render_betweenness_report(report: &BetweennessReport, top_n: usize) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "=== Betweenness Centrality | weight: {:?} | undirected: {} | norm: {} ===",
        report.weight_by, report.undirected, report.normalize
    );
    let _ = writeln!(
        out,
        "Nodes: {} | Top: {}",
        report.node_count,
        top_n.min(report.rankings.len())
    );
    let _ = writeln!(
        out,
        "{:<5} {:<24} {:>12} {:>12} {:>10} {:>10}",
        "Rank", "Node", "Score", "RawScore", "InFlows", "OutFlows"
    );

    for item in report.rankings.iter().take(top_n) {
        let _ = writeln!(
            out,
            "{:<5} {:<24} {:>12.6} {:>12.2} {:>10} {:>10}",
            item.rank, item.node, item.score, item.raw_score, item.in_flows, item.out_flows
        );
    }

    out
}

pub fn write_betweenness_report_file<P: AsRef<Path>>(
    report: &BetweennessReport,
    top_n: usize,
    path: P,
) -> Result<(), BetweennessError> {
    let path_ref = path.as_ref();
    let text = render_betweenness_report(report, top_n);
    fs::write(path_ref, text).map_err(|e| BetweennessError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })
}

pub fn write_betweenness_chart<P: AsRef<Path>>(
    report: &BetweennessReport,
    top_n: usize,
    output_png: P,
) -> Result<(), BetweennessError> {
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
            (short, r.score)
        })
        .collect();

    let raw_max = items
        .iter()
        .map(|(_, s)| *s)
        .fold(0.0_f64, f64::max);

    let all_zero = raw_max <= 1e-12;
    let y_max = if all_zero { 1.0 } else { raw_max * 1.15 };
    let y_min = -(y_max * 0.12);

    let title = format!(
        "Top {} Betweenness ({:?}, undirected={})",
        items.len(),
        report.weight_by,
        report.undirected
    );

    let root = BitMapBackend::new(path_ref, (1280, 620)).into_drawing_area();
    root.fill(&WHITE).map_err(|e| BetweennessError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })?;

    let mut chart = ChartBuilder::on(&root)
        .caption(&title, ("sans-serif", 22).into_font())
        .margin(20)
        .x_label_area_size(30)
        .y_label_area_size(80)
        .build_cartesian_2d(0.0..(items.len().max(1) as f64), y_min..y_max)
        .map_err(|e| BetweennessError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    chart
        .configure_mesh()
        .y_desc("Betweenness score")
        .y_label_formatter(&|y| {
            if *y < 0.0 {
                String::new()
            } else {
                format!("{y:.2}")
            }
        })
        .x_labels(0)
        .draw()
        .map_err(|e| BetweennessError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let bar_style = MAGENTA.mix(0.78).filled();

    chart
        .draw_series(items.iter().enumerate().map(|(i, (_, score))| {
            let x0 = i as f64 + 0.18;
            let x1 = i as f64 + 0.82;
            Rectangle::new([(x0, 0.0), (x1, *score)], bar_style)
        }))
        .map_err(|e| BetweennessError::FileWrite {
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
        .map_err(|e| BetweennessError::FileWrite {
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
                "All betweenness scores = 0.0 (no multi-hop paths of length >= 2)",
                (mid_x, mid_y),
                note_style,
            )))
            .map_err(|e| BetweennessError::FileWrite {
                path: path_ref.display().to_string(),
                message: e.to_string(),
            })?;
    }

    root.present().map_err(|e| BetweennessError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })?;

    Ok(())
}