use neo4rs::{query, BoltType, ConfigBuilder, Graph};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

pub const FEATURE_DIM: usize = 5;
pub const HIDDEN_DIM: usize = 10;
pub const DEFAULT_MLIR_REL_PATH: &str = "model/trained_gcn_model.mlir";

#[derive(Debug, Error)]
pub enum GcnInferError {
    #[error("neo4j error: {0}")]
    Neo4j(#[from] neo4rs::Error),
    #[error("neo4j deserialization error: {0}")]
    Neo4jDe(#[from] neo4rs::DeError),
    #[error("invalid neo4j configuration: {0}")]
    Neo4jConfig(String),
    #[error("invalid weight matrix dimensions: {0}")]
    InvalidWeights(String),
    #[error("failed to parse MLIR model '{path}': {reason}")]
    MlirParse { path: String, reason: String },
}

#[derive(Debug, Clone)]
pub struct Neo4jEnvConfig {
    pub uri: String,
    pub username: String,
    pub password: String,
    pub database: String,
    pub batch_size: usize,
    pub threshold: f64,
    pub mlir_path: PathBuf,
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

        let threshold = std::env::var("GCN_THRESHOLD")
            .ok()
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v > 0.0 && *v < 1.0)
            .unwrap_or(0.5);

        let mlir_path = std::env::var("GCN_MLIR_PATH")
            .map(PathBuf::from)
            .unwrap_or_else(|_| resolve_default_mlir_path());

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
            threshold,
            mlir_path,
        }
    }
}

pub fn resolve_default_mlir_path() -> PathBuf {
    let manifest_candidate = Path::new(env!("CARGO_MANIFEST_DIR")).join(DEFAULT_MLIR_REL_PATH);
    if manifest_candidate.exists() {
        return manifest_candidate;
    }
    PathBuf::from(DEFAULT_MLIR_REL_PATH)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Matrix {
    pub rows: usize,
    pub cols: usize,
    pub data: Vec<f64>,
}

impl Matrix {
    pub fn new(rows: usize, cols: usize, data: Vec<f64>) -> Result<Self, GcnInferError> {
        let expected = rows.saturating_mul(cols);
        if data.len() != expected {
            return Err(GcnInferError::InvalidWeights(format!(
                "expected {expected} elements for {rows}x{cols} matrix, got {}",
                data.len()
            )));
        }
        Ok(Self { rows, cols, data })
    }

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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GcnWeights {
    pub w1: Matrix, // [in_dim x hidden_dim]
    pub b1: Vec<f64>, // [hidden_dim]
    pub w2: Matrix, // [hidden_dim x 1]
    pub b2: f64,
}

impl GcnWeights {
    pub fn validate(&self) -> Result<(), GcnInferError> {
        if self.w1.rows != FEATURE_DIM {
            return Err(GcnInferError::InvalidWeights(format!(
                "w1.rows must be {FEATURE_DIM}, got {}",
                self.w1.rows
            )));
        }
        if self.b1.len() != self.w1.cols {
            return Err(GcnInferError::InvalidWeights(format!(
                "b1 length ({}) must equal w1.cols ({})",
                self.b1.len(),
                self.w1.cols
            )));
        }
        if self.w2.rows != self.w1.cols || self.w2.cols != 1 {
            return Err(GcnInferError::InvalidWeights(format!(
                "w2 dimensions ({}x{}) must match ({}x1)",
                self.w2.rows, self.w2.cols, self.w1.cols
            )));
        }
        Ok(())
    }

    /// Fallback weights matching `model/trained_gcn_model.mlir` (`5 -> 10 -> 1`).
    pub fn trained_from_mlir() -> Result<Self, GcnInferError> {
        let w1 = Matrix::new(
            FEATURE_DIM,
            HIDDEN_DIM,
            vec![
                 0.05760074, -0.24854955, -0.21564209, -0.09362217, -0.33957343,
                 0.26012584, -0.21135159,  0.36073790, -0.04730806,  0.26596820,
                 0.34337460,  0.00568066,  0.00417807, -0.02928785,  0.10166961,
                -0.21560308, -0.29156732,  0.04710659, -0.30541013,  0.10650443,
                 0.62727379, -0.30698040,  0.01831615,  0.01372140, -0.28669571,
                -0.17289430,  0.17118318,  0.02541132,  0.40573261,  0.08357422,
                 0.61747841,  0.24942541,  0.03850846,  0.12815668,  0.11911198,
                -0.09821875, -0.32510134, -0.36335657,  0.27484548, -0.35917870,
                -0.09851259, -0.25719955, -0.12823562,  0.26398676,  0.09210750,
                -0.12040813, -0.29872658, -0.09124487, -0.07621298,  0.39301268,
            ],
        )?;
        let b1 = vec![0.0; HIDDEN_DIM];
        let w2 = Matrix::new(
            HIDDEN_DIM,
            1,
            vec![
                 0.82327325,
                -0.12953372,
                -0.25746707,
                -0.17464582,
                 0.02855210,
                 0.01608543,
                -0.23779221,
                -0.39014536,
                 0.32137543,
                -0.34731432,
            ],
        )?;
        let b2 = -1.41381788;

        let weights = Self { w1, b1, w2, b2 };
        weights.validate()?;
        Ok(weights)
    }

    pub fn from_mlir_file(path: impl AsRef<Path>) -> Result<Self, GcnInferError> {
        let path_ref = path.as_ref();
        let content = fs::read_to_string(path_ref).map_err(|e| GcnInferError::MlirParse {
            path: path_ref.display().to_string(),
            reason: e.to_string(),
        })?;
        Self::from_mlir_str(&content, &path_ref.display().to_string())
    }

    pub fn from_mlir_str(content: &str, source_label: &str) -> Result<Self, GcnInferError> {
        let w1_vals = parse_dense_f64_after(content, "%w_proj")
            .map_err(|reason| GcnInferError::MlirParse {
                path: source_label.to_string(),
                reason,
            })?;
        let w2_vals = parse_dense_f64_after(content, "%w_out")
            .map_err(|reason| GcnInferError::MlirParse {
                path: source_label.to_string(),
                reason,
            })?;
        let b2 = parse_scalar_after(content, "%b_out")
            .map_err(|reason| GcnInferError::MlirParse {
                path: source_label.to_string(),
                reason,
            })?;

        let cols = if w1_vals.len() % FEATURE_DIM == 0 && !w1_vals.is_empty() {
            w1_vals.len() / FEATURE_DIM
        } else {
            HIDDEN_DIM
        };

        let w1 = Matrix::new(FEATURE_DIM, cols, w1_vals)?;
        let b1 = vec![0.0; cols];
        let w2 = Matrix::new(w2_vals.len(), 1, w2_vals)?;

        let weights = Self { w1, b1, w2, b2 };
        weights.validate()?;
        Ok(weights)
    }

    pub fn from_json_file(path: impl AsRef<Path>) -> Result<Self, GcnInferError> {
        let raw = fs::read_to_string(path.as_ref())
            .map_err(|e| GcnInferError::InvalidWeights(format!("read error: {e}")))?;
        let weights: Self = serde_json::from_str(&raw)
            .map_err(|e| GcnInferError::InvalidWeights(format!("JSON parse error: {e}")))?;
        weights.validate()?;
        Ok(weights)
    }
}

fn parse_dense_f64_after(content: &str, marker: &str) -> Result<Vec<f64>, String> {
    let start_marker = content
        .find(marker)
        .ok_or_else(|| format!("missing marker '{marker}'"))?;
    let tail = &content[start_marker..];
    let dense_idx = tail
        .find("dense<")
        .ok_or_else(|| format!("missing dense< after '{marker}'"))?;
    let after_dense = &tail[dense_idx + "dense<".len()..];
    let end_idx = after_dense
        .find('>')
        .ok_or_else(|| format!("unterminated dense< after '{marker}'"))?;
    let inside = &after_dense[..end_idx];

    let mut nums = Vec::new();
    for token in inside.split(|ch: char| ch == ',' || ch == '[' || ch == ']' || ch.is_whitespace()) {
        if token.is_empty() {
            continue;
        }
        let val = token
            .parse::<f64>()
            .map_err(|e| format!("invalid float '{token}' in {marker}: {e}"))?;
        nums.push(val);
    }
    if nums.is_empty() {
        return Err(format!("empty dense tensor for {marker}"));
    }
    Ok(nums)
}

fn parse_scalar_after(content: &str, marker: &str) -> Result<f64, String> {
    let start_marker = content
        .find(marker)
        .ok_or_else(|| format!("missing marker '{marker}'"))?;
    let tail = &content[start_marker..];
    let eq_idx = tail
        .find('=')
        .ok_or_else(|| format!("missing '=' after '{marker}'"))?;
    let after_eq = &tail[eq_idx + 1..];

    let search_slice = after_eq
        .find("constant")
        .map(|idx| &after_eq[idx + "constant".len()..])
        .unwrap_or(after_eq);

    for token in search_slice.split(|ch: char| ch.is_whitespace() || ch == ':') {
        let trimmed = token.trim_matches(|c: char| matches!(c, ',' | ';' | '(' | ')'));
        if trimmed.is_empty() {
            continue;
        }
        let is_float_candidate = trimmed
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | 'e' | 'E'))
            && trimmed.chars().any(|c| c.is_ascii_digit());

        if is_float_candidate {
            return trimmed
                .parse::<f64>()
                .map_err(|e| format!("invalid scalar '{trimmed}' for {marker}: {e}"));
        }
    }

    Err(format!("missing scalar float after '{marker}'"))
}

#[derive(Debug, Clone)]
pub struct LoadedNeo4jGraph {
    pub host_names: Vec<String>,
    pub features: Matrix, // [N x 5]
    pub labels: Vec<u8>,  // [N], 1 = attack, 0 = normal
    pub edges: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClassificationMetrics {
    pub tp: usize,
    pub fp: usize,
    pub fn_count: usize,
    pub tn: usize,
    pub precision: f64,
    pub recall: f64,
    pub f1: f64,
}

pub async fn connect_neo4j(cfg: &Neo4jEnvConfig) -> Result<Graph, GcnInferError> {
    let neo_cfg = ConfigBuilder::new()
        .uri(cfg.uri.as_str())
        .user(cfg.username.as_str())
        .password(cfg.password.as_str())
        .db(cfg.database.as_str())
        .build()
        .map_err(|e| GcnInferError::Neo4jConfig(e.to_string()))?;

    let graph = Graph::connect(neo_cfg).await?;
    Ok(graph)
}

pub async fn load_host_flow_graph(
    neo: &Graph,
    split_filter: Option<&str>,
) -> Result<LoadedNeo4jGraph, GcnInferError> {
    let mut host_names = Vec::new();
    let mut feats_flat = Vec::new();
    let mut labels = Vec::new();

    let node_cypher = match split_filter {
        Some("train") => {
            "MATCH (h:Host)
             WHERE coalesce(h.in_train, true) = true
             RETURN h.name AS name,
                    coalesce(h.train_feat_deg_log, h.feat_deg_log, 0.0) AS f0,
                    coalesce(h.train_feat_flows_log, h.feat_flows_log, 0.0) AS f1,
                    coalesce(h.train_feat_bytes_log, h.feat_bytes_log, 0.0) AS f2,
                    coalesce(h.train_feat_packets_log, h.feat_packets_log, 0.0) AS f3,
                    coalesce(h.train_feat_syn_ratio, h.feat_syn_ratio, 0.0) AS f4,
                    coalesce(h.train_label_attack, h.label_attack, 0.0) AS lbl
             ORDER BY h.name ASC"
        }
        Some("test") => {
            "MATCH (h:Host)
             WHERE coalesce(h.in_test, true) = true
             RETURN h.name AS name,
                    coalesce(h.test_feat_deg_log, h.feat_deg_log, 0.0) AS f0,
                    coalesce(h.test_feat_flows_log, h.feat_flows_log, 0.0) AS f1,
                    coalesce(h.test_feat_bytes_log, h.feat_bytes_log, 0.0) AS f2,
                    coalesce(h.test_feat_packets_log, h.feat_packets_log, 0.0) AS f3,
                    coalesce(h.test_feat_syn_ratio, h.feat_syn_ratio, 0.0) AS f4,
                    coalesce(h.test_label_attack, h.label_attack, 0.0) AS lbl
             ORDER BY h.name ASC"
        }
        _ => {
            "MATCH (h:Host)
             RETURN h.name AS name,
                    coalesce(h.feat_deg_log, 0.0) AS f0,
                    coalesce(h.feat_flows_log, 0.0) AS f1,
                    coalesce(h.feat_bytes_log, 0.0) AS f2,
                    coalesce(h.feat_packets_log, 0.0) AS f3,
                    coalesce(h.feat_syn_ratio, 0.0) AS f4,
                    coalesce(h.label_attack, 0.0) AS lbl
             ORDER BY h.name ASC"
        }
    };

    let mut node_rows = neo.execute(query(node_cypher)).await?;
    while let Some(row) = node_rows.next().await? {
        let name: String = row.get("name")?;
        let f0: f64 = row.get("f0")?;
        let f1: f64 = row.get("f1")?;
        let f2: f64 = row.get("f2")?;
        let f3: f64 = row.get("f3")?;
        let f4: f64 = row.get("f4")?;
        let lbl: f64 = row.get("lbl")?;

        host_names.push(name);
        feats_flat.extend_from_slice(&[f0, f1, f2, f3, f4]);
        labels.push(if lbl >= 0.5 { 1 } else { 0 });
    }

    let n = host_names.len();
    let features = Matrix::new(n, FEATURE_DIM, feats_flat)?;

    let mut edges = Vec::new();
    let edge_cypher = match split_filter {
        Some(s) if s == "train" || s == "test" => {
            "MATCH (s:Host)-[r:FLOW {split: $split}]->(d:Host)
             RETURN s.name AS src, d.name AS dst"
        }
        _ => {
            "MATCH (s:Host)-[:FLOW]->(d:Host)
             RETURN s.name AS src, d.name AS dst"
        }
    };

    let mut edge_q = query(edge_cypher);
    if let Some(s) = split_filter.filter(|s| *s == "train" || *s == "test") {
        edge_q = edge_q.param("split", s);
    }

    let mut edge_rows = neo.execute(edge_q).await?;
    while let Some(row) = edge_rows.next().await? {
        let src: String = row.get("src")?;
        let dst: String = row.get("dst")?;
        edges.push((src, dst));
    }

    Ok(LoadedNeo4jGraph {
        host_names,
        features,
        labels,
        edges,
    })
}

pub fn gcn_propagate(host_names: &[String], edges: &[(String, String)], h: &Matrix) -> Matrix {
    let n = host_names.len();
    if n == 0 {
        return Matrix::zeros(0, h.cols);
    }

    let mut idx_map = BTreeMap::new();
    for (i, name) in host_names.iter().enumerate() {
        idx_map.insert(name.as_str(), i);
    }

    let mut adj = vec![vec![0.0_f64; n]; n];
    for i in 0..n {
        adj[i][i] = 1.0;
    }
    for (src, dst) in edges {
        if let (Some(&u), Some(&v)) = (idx_map.get(src.as_str()), idx_map.get(dst.as_str())) {
            adj[u][v] = 1.0;
            adj[v][u] = 1.0;
        }
    }

    let deg_inv_sqrt: Vec<f64> = adj
        .iter()
        .map(|row| {
            let deg: f64 = row.iter().sum();
            if deg > 0.0 { 1.0 / deg.sqrt() } else { 0.0 }
        })
        .collect();

    let mut out = Matrix::zeros(n, h.cols);
    for i in 0..n {
        for c in 0..h.cols {
            let mut sum = 0.0;
            for j in 0..n {
                sum += adj[i][j] * deg_inv_sqrt[i] * deg_inv_sqrt[j] * h.get(j, c);
            }
            out.set(i, c, sum);
        }
    }
    out
}

pub fn matmul(a: &Matrix, b: &Matrix) -> Result<Matrix, GcnInferError> {
    if a.cols != b.rows {
        return Err(GcnInferError::InvalidWeights(format!(
            "matmul mismatch: {}x{} * {}x{}",
            a.rows, a.cols, b.rows, b.cols
        )));
    }
    let mut out = Matrix::zeros(a.rows, b.cols);
    for r in 0..a.rows {
        for c in 0..b.cols {
            let mut sum = 0.0;
            for k in 0..a.cols {
                sum += a.get(r, k) * b.get(k, c);
            }
            out.set(r, c, sum);
        }
    }
    Ok(out)
}

pub fn sigmoid(x: f64) -> f64 {
    if x >= 0.0 {
        1.0 / (1.0 + (-x).exp())
    } else {
        let ex = x.exp();
        ex / (1.0 + ex)
    }
}

pub fn run_trained_gcn_forward(
    graph: &LoadedNeo4jGraph,
    weights: &GcnWeights,
) -> Result<Vec<f64>, GcnInferError> {
    weights.validate()?;
    let xw = matmul(&graph.features, &weights.w1)?;
    let agg = gcn_propagate(&graph.host_names, &graph.edges, &xw);

    let probs = (0..graph.host_names.len())
        .map(|r| {
            let mut logit = weights.b2;
            for k in 0..weights.w2.rows {
                logit += agg.get(r, k) * weights.w2.get(k, 0);
            }
            sigmoid(logit)
        })
        .collect();

    Ok(probs)
}

pub fn compute_metrics(labels: &[u8], probs: &[f64], threshold: f64) -> ClassificationMetrics {
    let mut tp = 0usize;
    let mut fp = 0usize;
    let mut fn_count = 0usize;
    let mut tn = 0usize;

    for (&y_true, &prob) in labels.iter().zip(probs.iter()) {
        let pred = prob >= threshold;
        match (y_true >= 1, pred) {
            (true, true) => tp += 1,
            (false, true) => fp += 1,
            (true, false) => fn_count += 1,
            (false, false) => tn += 1,
        }
    }

    let precision = if tp + fp > 0 { tp as f64 / (tp + fp) as f64 } else { 0.0 };
    let recall = if tp + fn_count > 0 { tp as f64 / (tp + fn_count) as f64 } else { 0.0 };
    let f1 = if precision + recall > 0.0 {
        2.0 * precision * recall / (precision + recall)
    } else {
        0.0
    };

    ClassificationMetrics { tp, fp, fn_count, tn, precision, recall, f1 }
}

pub async fn write_gcn_predictions_to_neo4j(
    neo: &Graph,
    host_names: &[String],
    probs: &[f64],
    threshold: f64,
    batch_size: usize,
) -> Result<usize, GcnInferError> {
    let mut rows: Vec<HashMap<String, BoltType>> = Vec::with_capacity(host_names.len());
    let mut flagged_count = 0usize;

    for (name, &prob) in host_names.iter().zip(probs.iter()) {
        let flagged = prob >= threshold;
        if flagged {
            flagged_count += 1;
        }
        let mut m = HashMap::new();
        m.insert("name".to_string(), name.clone().into());
        m.insert("gcn_prob".to_string(), prob.into());
        m.insert("gcn_flagged".to_string(), flagged.into());
        rows.push(m);
    }

    for chunk in rows.chunks(batch_size.max(1)) {
        neo.run(
            query(
                "UNWIND $rows AS row
                 MATCH (h:Host {name: row.name})
                 SET h.gcn_prob = row.gcn_prob,
                     h.gcn_flagged = row.gcn_flagged",
            )
            .param("rows", chunk.to_vec()),
        )
        .await?;
    }

    Ok(flagged_count)
}