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
pub enum SimilarityError {
    #[error("failed to read CSV '{path}': {message}")]
    CsvRead { path: String, message: String },
    #[error("failed to write file '{path}': {message}")]
    FileWrite { path: String, message: String },
    #[error("invalid similarity config: {0}")]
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
pub enum SimilarityMetric {
    Jaccard,
    Cosine,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NeighborDirection {
    Outgoing,
    Incoming,
    Both,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimilarityWeightBy {
    FlowCount,
    TotalBytes,
    AttackCount,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NodeSimilarityConfig {
    pub metric: SimilarityMetric,
    pub direction: NeighborDirection,
    pub weight_by: SimilarityWeightBy,
    /// Minimum similarity score in [0.0, 1.0] required to keep a pair.
    pub min_similarity: f64,
    /// Maximum number of top similar pairs returned (0 = unlimited).
    pub top_k: usize,
    /// Optional filter to include only pairs where at least one node is in this set.
    pub focus_nodes: Vec<String>,
}

impl Default for NodeSimilarityConfig {
    fn default() -> Self {
        Self {
            metric: SimilarityMetric::Jaccard,
            direction: NeighborDirection::Outgoing,
            weight_by: SimilarityWeightBy::FlowCount,
            min_similarity: 0.1,
            top_k: 25,
            focus_nodes: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct NodePairSimilarity {
    pub rank: usize,
    pub node_a: String,
    pub node_b: String,
    pub similarity: f64,
    pub shared_neighbors: usize,
    pub union_or_norm_info: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NodeSimilarityReport {
    pub metric: SimilarityMetric,
    pub direction: NeighborDirection,
    pub weight_by: SimilarityWeightBy,
    pub min_similarity: f64,
    pub pairs_evaluated: usize,
    pub pairs: Vec<NodePairSimilarity>,
}

pub fn load_traffic_rows<P: AsRef<Path>>(path: P) -> Result<Vec<TrafficRow>, SimilarityError> {
    let path_ref = path.as_ref();
    let mut reader = ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_path(path_ref)
        .map_err(|e| SimilarityError::CsvRead {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let mut rows = Vec::new();
    for rec in reader.deserialize::<TrafficRow>() {
        let row = rec.map_err(|e| SimilarityError::CsvRead {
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

fn edge_weight(w: &FlowEdge, by: SimilarityWeightBy) -> f64 {
    match by {
        SimilarityWeightBy::FlowCount => w.flow_count as f64,
        SimilarityWeightBy::TotalBytes => w.total_bytes.max(0.0),
        SimilarityWeightBy::AttackCount => w.attack_count as f64,
    }
}

fn collect_neighbor_weights(
    graph: &DiGraph<NetworkNode, FlowEdge>,
    u: NodeIndex,
    direction: NeighborDirection,
    weight_by: SimilarityWeightBy,
) -> BTreeMap<usize, f64> {
    let mut map: BTreeMap<usize, f64> = BTreeMap::new();

    if matches!(
        direction,
        NeighborDirection::Outgoing | NeighborDirection::Both
    ) {
        for e in graph.edges_directed(u, Direction::Outgoing) {
            let w = edge_weight(e.weight(), weight_by);
            if w > 0.0 {
                *map.entry(e.target().index()).or_insert(0.0) += w;
            }
        }
    }

    if matches!(
        direction,
        NeighborDirection::Incoming | NeighborDirection::Both
    ) {
        for e in graph.edges_directed(u, Direction::Incoming) {
            let w = edge_weight(e.weight(), weight_by);
            if w > 0.0 {
                *map.entry(e.source().index()).or_insert(0.0) += w;
            }
        }
    }

    map
}

fn jaccard_pair(
    a: &BTreeMap<usize, f64>,
    b: &BTreeMap<usize, f64>,
) -> Option<(f64, usize, String)> {
    if a.is_empty() || b.is_empty() {
        return None;
    }

    let mut shared = 0usize;
    for key in a.keys() {
        if b.contains_key(key) {
            shared += 1;
        }
    }

    let mut union_keys: BTreeSet<usize> = a.keys().copied().collect();
    union_keys.extend(b.keys().copied());
    let union_len = union_keys.len();
    if union_len == 0 {
        return None;
    }

    let score = (shared as f64) / (union_len as f64);
    Some((score, shared, format!("union={union_len}")))
}

fn cosine_pair(
    a: &BTreeMap<usize, f64>,
    b: &BTreeMap<usize, f64>,
) -> Option<(f64, usize, String)> {
    if a.is_empty() || b.is_empty() {
        return None;
    }

    let mut dot = 0.0;
    let mut shared = 0usize;
    for (k, wa) in a {
        if let Some(wb) = b.get(k) {
            dot += wa * wb;
            if *wa > 0.0 && *wb > 0.0 {
                shared += 1;
            }
        }
    }

    let norm_a = a.values().map(|v| v * v).sum::<f64>().sqrt();
    let norm_b = b.values().map(|v| v * v).sum::<f64>().sqrt();
    if norm_a <= 0.0 || norm_b <= 0.0 {
        return None;
    }

    let score = (dot / (norm_a * norm_b)).clamp(0.0, 1.0);
    Some((
        score,
        shared,
        format!("||a||={norm_a:.1},||b||={norm_b:.1}"),
    ))
}

pub fn compute_node_similarity(
    graph: &DiGraph<NetworkNode, FlowEdge>,
    cfg: &NodeSimilarityConfig,
) -> Result<NodeSimilarityReport, SimilarityError> {
    if !(0.0 <= cfg.min_similarity && cfg.min_similarity <= 1.0) {
        return Err(SimilarityError::InvalidConfig(
            "min_similarity must be between 0.0 and 1.0".into(),
        ));
    }

    let mut ordered_nodes: Vec<NodeIndex> = graph.node_indices().collect();
    ordered_nodes.sort_by(|a, b| graph[*a].name.cmp(&graph[*b].name));

    let focus_set: BTreeSet<String> = cfg
        .focus_nodes
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    let vectors: Vec<BTreeMap<usize, f64>> = (0..graph.node_count())
        .map(|i| {
            collect_neighbor_weights(graph, NodeIndex::new(i), cfg.direction, cfg.weight_by)
        })
        .collect();

    let mut candidates = Vec::new();
    let mut pairs_evaluated = 0usize;

    for (i, &u) in ordered_nodes.iter().enumerate() {
        for &v in ordered_nodes.iter().skip(i + 1) {
            let name_u = &graph[u].name;
            let name_v = &graph[v].name;

            if !focus_set.is_empty()
                && !focus_set.contains(name_u)
                && !focus_set.contains(name_v)
            {
                continue;
            }

            pairs_evaluated += 1;
            let vec_u = &vectors[u.index()];
            let vec_v = &vectors[v.index()];

            let computed = match cfg.metric {
                SimilarityMetric::Jaccard => jaccard_pair(vec_u, vec_v),
                SimilarityMetric::Cosine => cosine_pair(vec_u, vec_v),
            };

            if let Some((sim, shared, info)) = computed
                && sim >= cfg.min_similarity
            {
                candidates.push(NodePairSimilarity {
                    rank: 0,
                    node_a: name_u.clone(),
                    node_b: name_v.clone(),
                    similarity: sim,
                    shared_neighbors: shared,
                    union_or_norm_info: info,
                });
            }
        }
    }

    candidates.sort_by(|a, b| {
        b.similarity
            .total_cmp(&a.similarity)
            .then_with(|| a.node_a.cmp(&b.node_a))
            .then_with(|| a.node_b.cmp(&b.node_b))
    });

    if cfg.top_k > 0 && candidates.len() > cfg.top_k {
        candidates.truncate(cfg.top_k);
    }

    for (idx, item) in candidates.iter_mut().enumerate() {
        item.rank = idx + 1;
    }

    Ok(NodeSimilarityReport {
        metric: cfg.metric,
        direction: cfg.direction,
        weight_by: cfg.weight_by,
        min_similarity: cfg.min_similarity,
        pairs_evaluated,
        pairs: candidates,
    })
}

pub fn render_similarity_report(report: &NodeSimilarityReport, max_rows: usize) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "=== Node Similarity | metric: {:?} | dir: {:?} | weight: {:?} ===",
        report.metric, report.direction, report.weight_by
    );
    let _ = writeln!(
        out,
        "MinSim: {:.3} | PairsEvaluated: {} | ReturnedPairs: {}",
        report.min_similarity,
        report.pairs_evaluated,
        report.pairs.len()
    );
    let _ = writeln!(
        out,
        "{:<5} {:<22} {:<22} {:>10} {:>8} {:<24}",
        "Rank", "Node A", "Node B", "Sim", "Shared", "Detail"
    );

    for p in report.pairs.iter().take(max_rows) {
        let _ = writeln!(
            out,
            "{:<5} {:<22} {:<22} {:>10.6} {:>8} {:<24}",
            p.rank, p.node_a, p.node_b, p.similarity, p.shared_neighbors, p.union_or_norm_info
        );
    }

    out
}

pub fn write_similarity_report_file<P: AsRef<Path>>(
    report: &NodeSimilarityReport,
    max_rows: usize,
    path: P,
) -> Result<(), SimilarityError> {
    let path_ref = path.as_ref();
    let text = render_similarity_report(report, max_rows);
    fs::write(path_ref, text).map_err(|e| SimilarityError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })
}

pub fn write_similarity_chart<P: AsRef<Path>>(
    report: &NodeSimilarityReport,
    top_n: usize,
    output_png: P,
) -> Result<(), SimilarityError> {
    let path_ref = output_png.as_ref();
    let items: Vec<(String, f64)> = report
        .pairs
        .iter()
        .take(top_n)
        .map(|p| {
            let short_a = p
                .node_a
                .replace("Guest_Device_", "G")
                .replace("Public_Web_Server", "PubWeb")
                .replace("File_Server", "FileSrv")
                .replace("AD_Server", "AD")
                .replace("DB_Server", "DB")
                .replace("SIEM_Log", "SIEM")
                .replace("VPN_ZTNA", "VPN");
            let short_b = p
                .node_b
                .replace("Guest_Device_", "G")
                .replace("Public_Web_Server", "PubWeb")
                .replace("File_Server", "FileSrv")
                .replace("AD_Server", "AD")
                .replace("DB_Server", "DB")
                .replace("SIEM_Log", "SIEM")
                .replace("VPN_ZTNA", "VPN");
            (format!("{short_a}-{short_b}"), p.similarity)
        })
        .collect();

    let max_sim = items
        .iter()
        .map(|(_, s)| *s)
        .fold(0.0_f64, f64::max)
        .max(0.05);

    let y_max = (max_sim * 1.15).min(1.08);
    let y_min = -(y_max * 0.12);

    let title = format!(
        "Top {} {:?} ({:?}, {:?})",
        items.len(),
        report.metric,
        report.direction,
        report.weight_by
    );

    let root = BitMapBackend::new(path_ref, (1320, 640)).into_drawing_area();
    root.fill(&WHITE).map_err(|e| SimilarityError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })?;

    let mut chart = ChartBuilder::on(&root)
        .caption(&title, ("sans-serif", 22).into_font())
        .margin(20)
        .x_label_area_size(30)
        .y_label_area_size(70)
        .build_cartesian_2d(0.0..(items.len().max(1) as f64), y_min..y_max)
        .map_err(|e| SimilarityError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    chart
        .configure_mesh()
        .y_desc("Similarity score")
        .y_label_formatter(&|y| {
            if *y < 0.0 {
                String::new()
            } else {
                format!("{y:.1}")
            }
        })
        .x_labels(0)
        .draw()
        .map_err(|e| SimilarityError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let bar_style = match report.metric {
        SimilarityMetric::Jaccard => BLUE.mix(0.78).filled(),
        SimilarityMetric::Cosine => GREEN.mix(0.78).filled(),
    };

    chart
        .draw_series(items.iter().enumerate().map(|(i, (_, sim))| {
            let x0 = i as f64 + 0.18;
            let x1 = i as f64 + 0.82;
            Rectangle::new([(x0, 0.0), (x1, *sim)], bar_style)
        }))
        .map_err(|e| SimilarityError::FileWrite {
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
        .map_err(|e| SimilarityError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    root.present().map_err(|e| SimilarityError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })?;

    Ok(())
}