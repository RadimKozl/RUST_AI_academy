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
pub enum EmbeddingError {
    #[error("failed to read CSV '{path}': {message}")]
    CsvRead { path: String, message: String },
    #[error("failed to write file '{path}': {message}")]
    FileWrite { path: String, message: String },
    #[error("target node '{0}' not found in graph")]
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

#[derive(Debug, Clone, PartialEq)]
pub struct Node2VecConfig {
    pub dimension: usize,
    pub walks_per_node: usize,
    pub walk_length: usize,
    pub window_size: usize,
    /// Return parameter p: low p keeps walk close to previous node.
    pub p: f64,
    /// In-out parameter q: q < 1 explores outward (DFS-like), q > 1 stays local (BFS-like).
    pub q: f64,
    pub seed: u64,
}

impl Default for Node2VecConfig {
    fn default() -> Self {
        Self {
            dimension: 16,
            walks_per_node: 20,
            walk_length: 8,
            window_size: 3,
            p: 1.0,
            q: 0.5,
            seed: 42,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct NodeEmbedding {
    pub node: String,
    pub degree: usize,
    pub norm: f64,
    pub vector: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NeighborSimilarity {
    pub rank: usize,
    pub candidate: String,
    pub cosine_similarity: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EmbeddingReport {
    pub query_node: String,
    pub dimension: usize,
    pub walks_per_node: usize,
    pub walk_length: usize,
    pub p: f64,
    pub q: f64,
    pub node_count: usize,
    pub embeddings: Vec<NodeEmbedding>,
    pub nearest_neighbors: Vec<NeighborSimilarity>,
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

    fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / ((1u64 << 53) as f64)
    }
}

pub fn load_traffic_rows<P: AsRef<Path>>(path: P) -> Result<Vec<TrafficRow>, EmbeddingError> {
    let path_ref = path.as_ref();
    let mut reader = ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_path(path_ref)
        .map_err(|e| EmbeddingError::CsvRead {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let mut rows = Vec::new();
    for rec in reader.deserialize::<TrafficRow>() {
        let row = rec.map_err(|e| EmbeddingError::CsvRead {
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

fn biased_step(
    prev: Option<usize>,
    curr: usize,
    adj: &[BTreeSet<usize>],
    p: f64,
    q: f64,
    rng: &mut SplitMix64,
) -> Option<usize> {
    let neighbors = &adj[curr];
    if neighbors.is_empty() {
        return None;
    }

    let mut candidates: Vec<(usize, f64)> = Vec::with_capacity(neighbors.len());
    let mut total_weight = 0.0;

    for &nxt in neighbors {
        let weight = match prev {
            None => 1.0,
            Some(prev_node) => {
                if nxt == prev_node {
                    1.0 / p.max(1e-6)
                } else if adj[prev_node].contains(&nxt) {
                    1.0
                } else {
                    1.0 / q.max(1e-6)
                }
            }
        };
        let w = weight.max(1e-9);
        total_weight += w;
        candidates.push((nxt, w));
    }

    let mut r = rng.next_f64() * total_weight;
    for (node, w) in &candidates {
        r -= *w;
        if r <= 0.0 {
            return Some(*node);
        }
    }
    candidates.last().map(|(node, _)| *node)
}

pub fn cosine_similarity(a: &[f64], b: &[f64]) -> f64 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let mut dot = 0.0;
    let mut norm_a = 0.0;
    let mut norm_b = 0.0;
    for i in 0..a.len() {
        dot += a[i] * b[i];
        norm_a += a[i] * a[i];
        norm_b += b[i] * b[i];
    }
    let denom = norm_a.sqrt() * norm_b.sqrt();
    if denom <= 1e-12 {
        0.0
    } else {
        (dot / denom).clamp(-1.0, 1.0)
    }
}

pub fn compute_node2vec_embeddings(
    graph: &DiGraph<NetworkNode, FlowEdge>,
    cfg: &Node2VecConfig,
    query_node: &str,
) -> Result<EmbeddingReport, EmbeddingError> {
    let n = graph.node_count();
    let dim = cfg.dimension.max(1);
    let walks_per_node = cfg.walks_per_node.max(1);
    let walk_length = cfg.walk_length.max(1);
    let window = cfg.window_size.max(1);

    let query_idx = graph
        .node_indices()
        .find(|&idx| graph[idx].name == query_node)
        .map(|idx| idx.index())
        .ok_or_else(|| EmbeddingError::NodeNotFound(query_node.to_string()))?;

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

    let mut rng = SplitMix64::new(cfg.seed);
    let mut co_occur: Vec<BTreeMap<usize, f64>> = vec![BTreeMap::new(); n];
    let mut context_total = vec![0.0_f64; n];
    let mut total_context_sum = 0.0_f64;

    for start in 0..n {
        for _ in 0..walks_per_node {
            let mut path = Vec::with_capacity(walk_length);
            path.push(start);
            let mut prev: Option<usize> = None;
            let mut curr = start;

            for _ in 1..walk_length {
                match biased_step(prev, curr, &adj, cfg.p, cfg.q, &mut rng) {
                    Some(nxt) => {
                        prev = Some(curr);
                        curr = nxt;
                        path.push(curr);
                    }
                    None => break,
                }
            }

            for i in 0..path.len() {
                let u = path[i];
                let left = i.saturating_sub(window);
                let right = (i + window + 1).min(path.len());
                for j in left..right {
                    if i == j {
                        continue;
                    }
                    let v = path[j];
                    let dist = i.abs_diff(j).max(1) as f64;
                    let contrib = 1.0 / dist;
                    *co_occur[u].entry(v).or_insert(0.0) += contrib;
                    context_total[v] += contrib;
                    total_context_sum += contrib;
                }
            }
        }
    }

    // Deterministic orthogonal-like coordinate basis for each context node v
    let mut basis_rng = SplitMix64::new(cfg.seed.wrapping_add(0xD1B5_4A32_D192_ED03));
    let mut basis: Vec<Vec<f64>> = Vec::with_capacity(n);
    for _ in 0..n {
        let mut vec = Vec::with_capacity(dim);
        let mut sum_sq = 0.0;
        for _ in 0..dim {
            let val = basis_rng.next_f64() * 2.0 - 1.0;
            sum_sq += val * val;
            vec.push(val);
        }
        let norm = sum_sq.sqrt().max(1e-12);
        for x in &mut vec {
            *x /= norm;
        }
        basis.push(vec);
    }

    let mut embeddings = Vec::with_capacity(n);
    for u in 0..n {
        let mut emb = vec![0.0_f64; dim];
        let u_total: f64 = co_occur[u].values().sum();
        if u_total > 0.0 && total_context_sum > 0.0 {
            for (&v, &uv_count) in &co_occur[u] {
                let v_total = context_total[v];
                if v_total > 0.0 {
                    let pmi = ((uv_count * total_context_sum) / (u_total * v_total))
                        .max(1e-9)
                        .ln()
                        .max(0.0);
                    if pmi > 0.0 {
                        for d in 0..dim {
                            emb[d] += pmi * basis[v][d];
                        }
                    }
                }
            }
        }

        let norm = emb.iter().map(|x| x * x).sum::<f64>().sqrt();
        if norm > 1e-12 {
            for x in &mut emb {
                *x /= norm;
            }
        }
        let final_norm = emb.iter().map(|x| x * x).sum::<f64>().sqrt();

        embeddings.push(NodeEmbedding {
            node: graph[NodeIndex::new(u)].name.clone(),
            degree: adj[u].len(),
            norm: final_norm,
            vector: emb,
        });
    }

    let query_vec = &embeddings[query_idx].vector;
    let mut nearest_neighbors: Vec<NeighborSimilarity> = embeddings
        .iter()
        .enumerate()
        .filter(|&(idx, _)| idx != query_idx)
        .map(|(_, item)| NeighborSimilarity {
            rank: 0,
            candidate: item.node.clone(),
            cosine_similarity: cosine_similarity(query_vec, &item.vector),
        })
        .collect();

    nearest_neighbors.sort_by(|a, b| {
        b.cosine_similarity
            .total_cmp(&a.cosine_similarity)
            .then_with(|| a.candidate.cmp(&b.candidate))
    });

    for (i, item) in nearest_neighbors.iter_mut().enumerate() {
        item.rank = i + 1;
    }

    Ok(EmbeddingReport {
        query_node: query_node.to_string(),
        dimension: dim,
        walks_per_node,
        walk_length,
        p: cfg.p,
        q: cfg.q,
        node_count: n,
        embeddings,
        nearest_neighbors,
    })
}

pub fn render_embedding_report(report: &EmbeddingReport, top_n: usize) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "=== Node2Vec Embeddings | query: {} | dim: {} | p: {:.2}, q: {:.2} ===",
        report.query_node, report.dimension, report.p, report.q
    );
    let _ = writeln!(
        out,
        "Nodes: {} | Walks/Node: {} | WalkLen: {}",
        report.node_count, report.walks_per_node, report.walk_length
    );
    let _ = writeln!(
        out,
        "\n--- Most Similar Nodes to '{}' (Cosine Similarity) ---",
        report.query_node
    );
    let _ = writeln!(
        out,
        "{:<5} {:<28} {:>14}",
        "Rank", "Candidate", "CosineSim"
    );

    for nb in report.nearest_neighbors.iter().take(top_n) {
        let _ = writeln!(
            out,
            "{:<5} {:<28} {:>14.6}",
            nb.rank, nb.candidate, nb.cosine_similarity
        );
    }

    out
}

pub fn write_embedding_report_file<P: AsRef<Path>>(
    report: &EmbeddingReport,
    top_n: usize,
    path: P,
) -> Result<(), EmbeddingError> {
    let path_ref = path.as_ref();
    let text = render_embedding_report(report, top_n);
    fs::write(path_ref, text).map_err(|e| EmbeddingError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })
}

pub fn write_embedding_similarity_chart<P: AsRef<Path>>(
    report: &EmbeddingReport,
    top_n: usize,
    output_png: P,
) -> Result<(), EmbeddingError> {
    let path_ref = output_png.as_ref();
    let items: Vec<(String, f64)> = report
        .nearest_neighbors
        .iter()
        .take(top_n)
        .map(|nb| {
            let short = nb
                .candidate
                .replace("Guest_Device_", "G")
                .replace("Public_Web_Server", "PubWeb")
                .replace("File_Server", "FileSrv")
                .replace("AD_Server", "AD")
                .replace("DB_Server", "DB")
                .replace("SIEM_Log", "SIEM")
                .replace("VPN_ZTNA", "VPN");
            (short, nb.cosine_similarity.max(0.0))
        })
        .collect();

    let raw_max = items.iter().map(|(_, v)| *v).fold(0.0_f64, f64::max);
    let y_max = if raw_max <= 1e-12 { 1.0 } else { raw_max * 1.15 };
    let y_min = -(y_max * 0.12);

    let title = format!(
        "Top {} Most Similar to {} (Node2Vec p={:.1}, q={:.1})",
        items.len(),
        report.query_node,
        report.p,
        report.q
    );

    let root = BitMapBackend::new(path_ref, (1280, 620)).into_drawing_area();
    root.fill(&WHITE).map_err(|e| EmbeddingError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })?;

    let mut chart = ChartBuilder::on(&root)
        .caption(&title, ("sans-serif", 22).into_font())
        .margin(20)
        .x_label_area_size(30)
        .y_label_area_size(80)
        .build_cartesian_2d(0.0..(items.len().max(1) as f64), y_min..y_max)
        .map_err(|e| EmbeddingError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    chart
        .configure_mesh()
        .y_desc("Cosine similarity")
        .y_label_formatter(&|y| {
            if *y < 0.0 {
                String::new()
            } else {
                format!("{y:.4}")
            }
        })
        .x_labels(0)
        .draw()
        .map_err(|e| EmbeddingError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let bar_style = CYAN.mix(0.8).filled();

    chart
        .draw_series(items.iter().enumerate().map(|(i, (_, val))| {
            let x0 = i as f64 + 0.18;
            let x1 = i as f64 + 0.82;
            Rectangle::new([(x0, 0.0), (x1, *val)], bar_style)
        }))
        .map_err(|e| EmbeddingError::FileWrite {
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
        .map_err(|e| EmbeddingError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    root.present().map_err(|e| EmbeddingError::FileWrite {
        path: path_ref.display().to_string(),
        message: e.to_string(),
    })?;

    Ok(())
}