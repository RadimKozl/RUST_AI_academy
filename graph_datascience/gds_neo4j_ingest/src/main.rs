use anyhow::{Context, Result};
use csv::ReaderBuilder;
use neo4rs::{ConfigBuilder, Graph, query};
use petgraph::Direction;
use petgraph::graph::{DiGraph, NodeIndex};
use petgraph::visit::EdgeRef;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum IngestError {
    #[error("failed to read CSV '{path}': {message}")]
    CsvRead { path: String, message: String },
    #[error("neo4j error: {0}")]
    Neo4j(#[from] neo4rs::Error),
    #[error("dimension mismatch: expected {expected} rows in matrix, got {actual}")]
    DimensionMismatch { expected: usize, actual: usize },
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
    #[serde(rename = "Fwd_Packets")]
    pub fwd_packets: Option<f64>,
    #[serde(rename = "Bwd_Packets")]
    pub bwd_packets: Option<f64>,
    #[serde(rename = "Flag_SYN_Count")]
    pub flag_syn_count: Option<f64>,
    #[serde(rename = "Label")]
    pub label: String,
}

#[derive(Debug, Clone)]
pub struct CleanedTrafficRow {
    pub src_node: String,
    pub dst_node: String,
    pub total_bytes: f64,
    pub total_packets: f64,
    pub syn_count: f64,
    pub is_attack: bool,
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
pub struct Matrix {
    pub rows: usize,
    pub cols: usize,
    pub data: Vec<f64>,
}

impl Matrix {
    pub fn zeros(rows: usize, cols: usize) -> Self {
        Self {
            rows,
            cols,
            data: vec![0.0; rows.saturating_mul(cols)],
        }
    }

    pub fn get(&self, r: usize, c: usize) -> f64 {
        self.data[r * self.cols + c]
    }

    pub fn set(&mut self, r: usize, c: usize, val: f64) {
        self.data[r * self.cols + c] = val;
    }
}

#[derive(Debug, Clone)]
pub struct Neo4jEnvConfig {
    pub uri: String,
    pub username: String,
    pub password: String,
    pub database: String,
    pub batch_size: usize,
}

impl Neo4jEnvConfig {
    pub fn from_env() -> Self {
        for candidate in [".env", "../.env", "../../.env", "../../../.env"] {
            if Path::new(candidate).exists() {
                let _ = dotenvy::from_path(candidate);
                break;
            }
        }
        let _ = dotenvy::dotenv();

        Self {
            uri: std::env::var("NEO4J_URI")
                .unwrap_or_else(|_| "bolt://localhost:7687".to_string()),
            username: std::env::var("NEO4J_USERNAME")
                .unwrap_or_else(|_| "neo4j".to_string()),
            password: std::env::var("NEO4J_PASSWORD")
                .unwrap_or_else(|_| "password".to_string()),
            database: std::env::var("NEO4J_DATABASE")
                .unwrap_or_else(|_| "neo4j".to_string()),
            batch_size: 500,
        }
    }
}

fn sanitize_nonneg(val: Option<f64>) -> f64 {
    match val {
        Some(v) if v.is_finite() && v > 0.0 => v,
        _ => 0.0,
    }
}

pub fn load_and_clean_rows<P: AsRef<Path>>(path: P) -> Result<(usize, Vec<CleanedTrafficRow>), IngestError> {
    let path_ref = path.as_ref();
    let mut reader = ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_path(path_ref)
        .map_err(|e| IngestError::CsvRead {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let mut raw_count = 0usize;
    let mut cleaned = Vec::new();

    for rec in reader.deserialize::<TrafficRow>() {
        let row = rec.map_err(|e| IngestError::CsvRead {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;
        raw_count += 1;

        let src = row.src_node.trim();
        let dst = row.dst_node.trim();
        if src.is_empty() || dst.is_empty() {
            continue;
        }

        let fwd_b = sanitize_nonneg(row.fwd_bytes);
        let bwd_b = sanitize_nonneg(row.bwd_bytes);
        let fwd_p = sanitize_nonneg(row.fwd_packets);
        let bwd_p = sanitize_nonneg(row.bwd_packets);
        let syn = sanitize_nonneg(row.flag_syn_count);

        let label_clean = row.label.trim();
        let is_attack = !label_clean.is_empty() && !label_clean.eq_ignore_ascii_case("normal");

        cleaned.push(CleanedTrafficRow {
            src_node: src.to_string(),
            dst_node: dst.to_string(),
            total_bytes: fwd_b + bwd_b,
            total_packets: fwd_p + bwd_p,
            syn_count: syn,
            is_attack,
        });
    }

    Ok((raw_count, cleaned))
}

pub fn build_traffic_graph(rows: &[CleanedTrafficRow]) -> DiGraph<NetworkNode, FlowEdge> {
    let mut names = BTreeSet::new();
    for r in rows {
        names.insert(r.src_node.clone());
        names.insert(r.dst_node.clone());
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
        let u = idx_map[r.src_node.as_str()];
        let v = idx_map[r.dst_node.as_str()];
        let entry = edges.entry((u, v)).or_default();
        entry.flows += 1;
        if r.is_attack {
            entry.attacks += 1;
        }
        entry.bytes += r.total_bytes;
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

pub fn prepare_dataset(
    graph: &DiGraph<NetworkNode, FlowEdge>,
    rows: &[CleanedTrafficRow],
) -> (Matrix, Vec<f64>) {
    let n = graph.node_count();
    let mut name_to_idx = BTreeMap::new();
    for idx in graph.node_indices() {
        name_to_idx.insert(graph[idx].name.as_str(), idx.index());
    }

    let mut deg = vec![0.0_f64; n];
    let mut seen_undir: BTreeSet<(usize, usize)> = BTreeSet::new();
    for u in graph.node_indices() {
        let ui = u.index();
        for e in graph.edges_directed(u, Direction::Outgoing) {
            let vi = e.target().index();
            if ui != vi {
                let pair = (ui.min(vi), ui.max(vi));
                if seen_undir.insert(pair) {
                    deg[ui] += 1.0;
                    deg[vi] += 1.0;
                }
            }
        }
    }

    let mut flows = vec![0.0_f64; n];
    let mut bytes = vec![0.0_f64; n];
    let mut packets = vec![0.0_f64; n];
    let mut syn = vec![0.0_f64; n];
    let mut attack_flows = vec![0usize; n];

    for r in rows {
        let u_opt = name_to_idx.get(r.src_node.as_str()).copied();
        let v_opt = name_to_idx.get(r.dst_node.as_str()).copied();

        let mut targets = [None, None];
        if let Some(u) = u_opt {
            targets[0] = Some(u);
        }
        if let Some(v) = v_opt {
            if Some(v) != u_opt {
                if targets[0].is_none() {
                    targets[0] = Some(v);
                } else {
                    targets[1] = Some(v);
                }
            }
        }

        for idx in targets.into_iter().flatten() {
            flows[idx] += 1.0;
            bytes[idx] += r.total_bytes;
            packets[idx] += r.total_packets;
            syn[idx] += r.syn_count;
            if r.is_attack {
                attack_flows[idx] += 1;
            }
        }
    }

    let mut raw = Matrix::zeros(n, 5);
    for i in 0..n {
        let syn_ratio = if packets[i] > 0.0 {
            (syn[i] / packets[i]).clamp(0.0, 1.0)
        } else {
            0.0
        };
        raw.set(i, 0, deg[i].ln_1p());
        raw.set(i, 1, flows[i].ln_1p());
        raw.set(i, 2, bytes[i].ln_1p());
        raw.set(i, 3, packets[i].ln_1p());
        raw.set(i, 4, syn_ratio);
    }

    let mut x = Matrix::zeros(n, 5);
    let nf = (n.max(1)) as f64;
    for c in 0..5 {
        let mean = (0..n).map(|r| raw.get(r, c)).sum::<f64>() / nf;
        let var = (0..n)
            .map(|r| {
                let d = raw.get(r, c) - mean;
                d * d
            })
            .sum::<f64>()
            / nf;
        let std = var.sqrt().max(1e-6);
        for r in 0..n {
            x.set(r, c, (raw.get(r, c) - mean) / std);
        }
    }

    let y = attack_flows
        .into_iter()
        .map(|a| if a > 0 { 1.0 } else { 0.0 })
        .collect();

    (x, y)
}

fn resolve_split_csv(split: &str) -> PathBuf {
    let dirty_name = format!("enterprise_network_traffic_dirty_{split}.csv");
    let clean_name = format!("enterprise_network_traffic_{split}.csv");
    let candidates = [
        PathBuf::from("data").join(&dirty_name),
        PathBuf::from(&dirty_name),
        PathBuf::from("data").join(&clean_name),
        PathBuf::from(&clean_name),
    ];
    candidates
        .into_iter()
        .find(|p| p.exists())
        .unwrap_or_else(|| PathBuf::from("data").join(dirty_name))
}

async fn ingest_split_to_neo4j(
    graph_db: &Graph,
    split: &str,
    graph: &DiGraph<NetworkNode, FlowEdge>,
    x: &Matrix,
    y: &[f64],
    batch_size: usize,
) -> Result<(), IngestError> {
    let n = graph.node_count();
    if x.rows != n || y.len() != n || x.cols < 5 {
        return Err(IngestError::DimensionMismatch {
            expected: n,
            actual: x.rows,
        });
    }

    let is_train = split == "train";
    let mut host_rows: Vec<HashMap<String, neo4rs::BoltType>> = Vec::with_capacity(n);
    for idx in graph.node_indices() {
        let i = idx.index();
        let mut m = HashMap::new();
        m.insert("name".into(), graph[idx].name.clone().into());
        m.insert("feat_deg_log".into(), x.get(i, 0).into());
        m.insert("feat_flows_log".into(), x.get(i, 1).into());
        m.insert("feat_bytes_log".into(), x.get(i, 2).into());
        m.insert("feat_packets_log".into(), x.get(i, 3).into());
        m.insert("feat_syn_ratio".into(), x.get(i, 4).into());
        m.insert("label_attack".into(), y[i].into());
        host_rows.push(m);
    }

    let host_cypher = if is_train {
        "UNWIND $rows AS row
         MERGE (h:Host {name: row.name})
         SET h.train_feat_deg_log = row.feat_deg_log,
             h.train_feat_flows_log = row.feat_flows_log,
             h.train_feat_bytes_log = row.feat_bytes_log,
             h.train_feat_packets_log = row.feat_packets_log,
             h.train_feat_syn_ratio = row.feat_syn_ratio,
             h.train_label_attack = row.label_attack,
             h.in_train = true"
    } else {
        "UNWIND $rows AS row
         MERGE (h:Host {name: row.name})
         SET h.test_feat_deg_log = row.feat_deg_log,
             h.test_feat_flows_log = row.feat_flows_log,
             h.test_feat_bytes_log = row.feat_bytes_log,
             h.test_feat_packets_log = row.feat_packets_log,
             h.test_feat_syn_ratio = row.feat_syn_ratio,
             h.test_label_attack = row.label_attack,
             h.feat_deg_log = row.feat_deg_log,
             h.feat_flows_log = row.feat_flows_log,
             h.feat_bytes_log = row.feat_bytes_log,
             h.feat_packets_log = row.feat_packets_log,
             h.feat_syn_ratio = row.feat_syn_ratio,
             h.label_attack = row.label_attack,
             h.in_test = true"
    };

    for chunk in host_rows.chunks(batch_size.max(1)) {
        graph_db
            .run(query(host_cypher).param("rows", chunk.to_vec()))
            .await?;
    }

    let mut edge_rows: Vec<HashMap<String, neo4rs::BoltType>> = Vec::with_capacity(graph.edge_count());
    for edge in graph.edge_references() {
        let w = edge.weight();
        let mut m = HashMap::new();
        m.insert("src".into(), graph[edge.source()].name.clone().into());
        m.insert("dst".into(), graph[edge.target()].name.clone().into());
        m.insert("split".into(), split.into());
        m.insert("flow_count".into(), (w.flow_count as i64).into());
        m.insert("attack_count".into(), (w.attack_count as i64).into());
        m.insert("total_bytes".into(), w.total_bytes.into());
        edge_rows.push(m);
    }

    for chunk in edge_rows.chunks(batch_size.max(1)) {
        graph_db
            .run(
                query(
                    "UNWIND $edges AS e
                     MATCH (s:Host {name: e.src}), (d:Host {name: e.dst})
                     MERGE (s)-[r:FLOW {split: e.split}]->(d)
                     SET r.flow_count = e.flow_count,
                         r.attack_count = e.attack_count,
                         r.total_bytes = e.total_bytes",
                )
                .param("edges", chunk.to_vec()),
            )
            .await?;
    }

    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let cfg = Neo4jEnvConfig::from_env();
    let neo_cfg = ConfigBuilder::new()
        .uri(&cfg.uri)
        .user(&cfg.username)
        .password(&cfg.password)
        .db(cfg.database.as_str())
        .build()
        .context("Invalid Neo4j driver configuration")?;

    let graph_db = Graph::connect(neo_cfg)
        .await
        .context("Failed to connect to Neo4j")?;
    graph_db
        .run(query("RETURN 1"))
        .await
        .context("Neo4j connectivity check failed")?;

    graph_db
        .run(query(
            "CREATE CONSTRAINT host_name_unique IF NOT EXISTS
             FOR (h:Host) REQUIRE h.name IS UNIQUE",
        ))
        .await?;

    for split in ["train", "test"] {
        let csv_path = resolve_split_csv(split);
        let (raw_cnt, cleaned_rows) = load_and_clean_rows(&csv_path)
            .with_context(|| format!("failed to load & clean '{}'", csv_path.display()))?;
        let graph = build_traffic_graph(&cleaned_rows);
        let (x, y) = prepare_dataset(&graph, &cleaned_rows);

        ingest_split_to_neo4j(&graph_db, split, &graph, &x, &y, cfg.batch_size).await?;
        println!(
            "[{split}] Cleaned {} -> {} rows | {} :Host nodes, {} :FLOW edges -> Neo4j db '{}'",
            raw_cnt,
            cleaned_rows.len(),
            graph.node_count(),
            graph.edge_count(),
            cfg.database
        );
    }

    Ok(())
}