use neo4rs::{query, BoltType, ConfigBuilder, Graph};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

pub const FEATURE_DIM: usize = 5;
pub const HIDDEN_DIM: usize = 10;
pub const DEFAULT_SAGE_MLIR_REL_PATH: &str = "model/trained_sage_model.mlir";

#[derive(Debug, Error)]
pub enum SageError {
    #[error("neo4j error: {0}")]
    Neo4j(#[from] neo4rs::Error),
    #[error("neo4j deserialization error: {0}")]
    Neo4jDe(#[from] neo4rs::DeError),
    #[error("invalid neo4j configuration: {0}")]
    Neo4jConfig(String),
    #[error("invalid weights or dimensions: {0}")]
    InvalidWeights(String),
    #[error("failed to parse SAGE MLIR '{path}': {reason}")]
    MlirParse { path: String, reason: String },
}

#[derive(Debug, Clone)]
pub struct SageEnvConfig {
    pub uri: String,
    pub username: String,
    pub password: String,
    pub database: String,
    pub batch_size: usize,
    pub threshold: f64,
    pub mlir_path: PathBuf,
}

impl SageEnvConfig {
    pub fn from_env() -> Self {
        for candidate in [".env", "../.env", "../../.env", "../../../.env"] {
            if Path::new(candidate).exists() {
                let _ = dotenvy::from_path(candidate);
                break;
            }
        }
        let _ = dotenvy::dotenv();

        let batch_size = std::env::var("SAGE_BATCH_SIZE")
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|&v| v > 0)
            .unwrap_or(500);

        let threshold = std::env::var("SAGE_THRESHOLD")
            .ok()
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v > 0.0 && *v < 1.0)
            .unwrap_or(0.5);

        let mlir_path = std::env::var("SAGE_MLIR_PATH")
            .map(PathBuf::from)
            .unwrap_or_else(|_| resolve_default_sage_mlir_path());

        Self {
            uri: std::env::var("NEO4J_URI")
                .unwrap_or_else(|_| "bolt://localhost:7687".to_string()),
            username: std::env::var("NEO4J_USERNAME")
                .unwrap_or_else(|_| "neo4j".to_string()),
            password: std::env::var("NEO4J_PASSWORD")
                .unwrap_or_else(|_| "password".to_string()),
            database: std::env::var("NEO4J_DATABASE")
                .unwrap_or_else(|_| "neo4j".to_string()),
            batch_size,
            threshold,
            mlir_path,
        }
    }
}

pub fn resolve_default_sage_mlir_path() -> PathBuf {
    let manifest_candidate =
        Path::new(env!("CARGO_MANIFEST_DIR")).join(DEFAULT_SAGE_MLIR_REL_PATH);
    if manifest_candidate.exists() {
        return manifest_candidate;
    }
    PathBuf::from(DEFAULT_SAGE_MLIR_REL_PATH)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Matrix {
    pub rows: usize,
    pub cols: usize,
    pub data: Vec<f64>,
}

impl Matrix {
    pub fn new(rows: usize, cols: usize, data: Vec<f64>) -> Result<Self, SageError> {
        let expected = rows.saturating_mul(cols);
        if data.len() != expected {
            return Err(SageError::InvalidWeights(format!(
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
pub struct SageWeights {
    pub w_proj: Matrix, // [FEATURE_DIM*2 x HIDDEN_DIM] = [10 x 10]
    pub w_out: Vec<f64>,  // [HIDDEN_DIM]
    pub b_out: f64,
}

impl SageWeights {
    pub fn validate(&self) -> Result<(), SageError> {
        let expected_in = FEATURE_DIM * 2;
        if self.w_proj.rows != expected_in || self.w_proj.cols != HIDDEN_DIM {
            return Err(SageError::InvalidWeights(format!(
                "w_proj must be {expected_in}x{HIDDEN_DIM}, got {}x{}",
                self.w_proj.rows, self.w_proj.cols
            )));
        }
        if self.w_out.len() != HIDDEN_DIM {
            return Err(SageError::InvalidWeights(format!(
                "w_out length must be {HIDDEN_DIM}, got {}",
                self.w_out.len()
            )));
        }
        Ok(())
    }

    pub fn trained_from_mlir_fallback() -> Result<Self, SageError> {
        Self::from_mlir_str(include_str!("../model/trained_sage_model.mlir"), "embedded")
            .or_else(|_| {
                let w_proj = Matrix::new(
                    FEATURE_DIM * 2,
                    HIDDEN_DIM,
                    vec![
                         0.11555191, -0.21944201, -0.14002494, -0.10707118, -0.29217538,  0.21856326, -0.19035727,  0.11275523, -0.12281478,  0.13222385,
                        -0.22666993, -0.15756706,  0.00847245,  0.00421756,  0.10445598, -0.20951651, -0.39946311, -0.18926285, -0.32182119,  0.28638152,
                         0.27696658, -0.31682743,  0.06312937,  0.07433669, -0.26932435, -0.15494571,  0.10155478,  0.09609759,  0.22348884,  0.20290113,
                         0.16524260,  0.14277786,  0.09303081,  0.17607441,  0.08698108, -0.09591829, -0.35371104, -0.26286218,  0.10066776, -0.15214271,
                         0.02182579, -0.20933956, -0.14352666,  0.17421749,  0.10643888, -0.10686704, -0.25165913, -0.19061048,  0.04316778,  0.25949368,
                        -0.08617164, -0.24176322, -0.21862558, -0.11476201, -0.29973479,  0.16707623,  0.11044985,  0.09582967,  0.06902863, -0.36874917,
                        -0.15198809,  0.17796246,  0.06926138, -0.28785077, -0.11070740,  0.02470458,  0.23654199, -0.08135870,  0.04677228,  0.20692619,
                         0.24771879,  0.07068967, -0.21257985,  0.21085057,  0.18840698,  0.18336521, -0.27889283,  0.20052946, -0.17834007, -0.01435653,
                        -0.31065454,  0.08922976, -0.15950096, -0.09626780,  0.15307708, -0.21184322,  0.15590945,  0.15346770,  0.12851928,  0.11544921,
                         0.16588631, -0.01804746, -0.20851702,  0.00449337,  0.12283434, -0.27930075,  0.11619559, -0.17648080,  0.14976859, -0.17565867,
                    ],
                )?;
                let w_out = vec![
                    -0.00223527, -0.21782396, -0.27003858, -0.19624765,  0.14323245,
                    -0.67832119, -1.48891313, -0.67291397, -0.49435003,  1.07659805,
                ];
                let weights = Self {
                    w_proj,
                    w_out,
                    b_out: -0.28227414,
                };
                weights.validate()?;
                Ok(weights)
            })
    }

    pub fn from_mlir_file(path: impl AsRef<Path>) -> Result<Self, SageError> {
        let p = path.as_ref();
        let content = fs::read_to_string(p).map_err(|e| SageError::MlirParse {
            path: p.display().to_string(),
            reason: e.to_string(),
        })?;
        Self::from_mlir_str(&content, &p.display().to_string())
    }

    pub fn from_mlir_str(content: &str, source: &str) -> Result<Self, SageError> {
        let w_proj_vals =
            parse_dense_f64_after(content, "%w_proj").map_err(|reason| SageError::MlirParse {
                path: source.to_string(),
                reason,
            })?;
        let w_out =
            parse_dense_f64_after(content, "%w_out").map_err(|reason| SageError::MlirParse {
                path: source.to_string(),
                reason,
            })?;
        let b_out =
            parse_scalar_after(content, "%b_out").map_err(|reason| SageError::MlirParse {
                path: source.to_string(),
                reason,
            })?;

        let w_proj = Matrix::new(FEATURE_DIM * 2, HIDDEN_DIM, w_proj_vals)?;
        let weights = Self {
            w_proj,
            w_out,
            b_out,
        };
        weights.validate()?;
        Ok(weights)
    }
}

fn parse_dense_f64_after(content: &str, marker: &str) -> Result<Vec<f64>, String> {
    let start = content
        .find(marker)
        .ok_or_else(|| format!("missing marker '{marker}'"))?;
    let tail = &content[start..];
    let dense_idx = tail
        .find("dense<")
        .ok_or_else(|| format!("missing dense< after '{marker}'"))?;
    let after_dense = &tail[dense_idx + "dense<".len()..];
    let end_idx = after_dense
        .find('>')
        .ok_or_else(|| format!("unterminated dense< after '{marker}'"))?;
    let inside = &after_dense[..end_idx];

    let mut nums = Vec::new();
    for token in inside.split(|c: char| matches!(c, ',' | '[' | ']' | ' ' | '\n' | '\r' | '\t')) {
        if token.is_empty() {
            continue;
        }
        nums.push(
            token
                .parse::<f64>()
                .map_err(|e| format!("invalid float '{token}' in {marker}: {e}"))?,
        );
    }
    if nums.is_empty() {
        return Err(format!("empty dense tensor for {marker}"));
    }
    Ok(nums)
}

fn parse_scalar_after(content: &str, marker: &str) -> Result<f64, String> {
    let start = content
        .find(marker)
        .ok_or_else(|| format!("missing marker '{marker}'"))?;
    let tail = &content[start..];
    let eq_idx = tail
        .find('=')
        .ok_or_else(|| format!("missing '=' after '{marker}'"))?;
    let after_eq = &tail[eq_idx + 1..];
    let search = after_eq
        .find("constant")
        .map(|i| &after_eq[i + "constant".len()..])
        .unwrap_or(after_eq);

    for token in search.split(|c: char| c.is_whitespace() || c == ':') {
        let trimmed = token.trim_matches(|c: char| matches!(c, ',' | ';' | '(' | ')'));
        if trimmed.is_empty() {
            continue;
        }
        if trimmed
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | 'e' | 'E'))
            && trimmed.chars().any(|c| c.is_ascii_digit())
        {
            return trimmed
                .parse::<f64>()
                .map_err(|e| format!("invalid scalar '{trimmed}' for {marker}: {e}"));
        }
    }
    Err(format!("missing scalar float after '{marker}'"))
}

#[derive(Debug, Clone)]
pub struct LoadedGraph {
    pub host_names: Vec<String>,
    pub features: Matrix, // [N x 5]
    pub labels: Vec<u8>,  // [N]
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

#[derive(Debug, Clone)]
pub struct SageOutput {
    pub embeddings: Vec<Vec<f64>>, // L2-normalized [N x 10]
    pub probs: Vec<f64>,           // sigmoid(emb · w_out + b_out)
}

pub async fn connect_neo4j(cfg: &SageEnvConfig) -> Result<Graph, SageError> {
    let neo_cfg = ConfigBuilder::new()
        .uri(cfg.uri.as_str())
        .user(cfg.username.as_str())
        .password(cfg.password.as_str())
        .db(cfg.database.as_str())
        .build()
        .map_err(|e| SageError::Neo4jConfig(e.to_string()))?;
    Graph::connect(neo_cfg).await.map_err(SageError::from)
}

pub async fn load_host_flow_graph(
    neo: &Graph,
    split_filter: Option<&str>,
) -> Result<LoadedGraph, SageError> {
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

    let mut rows = neo.execute(query(node_cypher)).await?;
    while let Some(row) = rows.next().await? {
        host_names.push(row.get("name")?);
        feats_flat.extend_from_slice(&[
            row.get("f0")?,
            row.get("f1")?,
            row.get("f2")?,
            row.get("f3")?,
            row.get("f4")?,
        ]);
        let lbl: f64 = row.get("lbl")?;
        labels.push(if lbl >= 0.5 { 1 } else { 0 });
    }

    let n = host_names.len();
    let features = Matrix::new(n, FEATURE_DIM, feats_flat)?;

    let mut edges = Vec::new();
    let edge_cypher = match split_filter {
        Some(s) if s == "train" || s == "test" => {
            "MATCH (s:Host)-[:FLOW {split: $split}]->(d:Host)
             RETURN s.name AS src, d.name AS dst"
        }
        _ => {
            "MATCH (s:Host)-[:FLOW]->(d:Host)
             RETURN s.name AS src, d.name AS dst"
        }
    };

    let mut q = query(edge_cypher);
    if let Some(s) = split_filter.filter(|s| *s == "train" || *s == "test") {
        q = q.param("split", s);
    }
    let mut edge_rows = neo.execute(q).await?;
    while let Some(row) = edge_rows.next().await? {
        edges.push((row.get("src")?, row.get("dst")?));
    }

    Ok(LoadedGraph {
        host_names,
        features,
        labels,
        edges,
    })
}

pub fn aggregate_neighbors_mean(
    host_names: &[String],
    edges: &[(String, String)],
    features: &Matrix,
) -> Matrix {
    let n = host_names.len();
    if n == 0 {
        return Matrix::zeros(0, features.cols);
    }

    let mut idx_map = BTreeMap::new();
    for (i, name) in host_names.iter().enumerate() {
        idx_map.insert(name.as_str(), i);
    }

    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (src, dst) in edges {
        if let (Some(&u), Some(&v)) = (idx_map.get(src.as_str()), idx_map.get(dst.as_str())) {
            if u != v {
                adj[u].push(v);
                adj[v].push(u);
            }
        }
    }

    let mut agg = Matrix::zeros(n, features.cols);
    for i in 0..n {
        if adj[i].is_empty() {
            for c in 0..features.cols {
                agg.set(i, c, features.get(i, c));
            }
        } else {
            let denom = adj[i].len() as f64;
            for c in 0..features.cols {
                let sum: f64 = adj[i].iter().map(|&nbr| features.get(nbr, c)).sum();
                agg.set(i, c, sum / denom);
            }
        }
    }
    agg
}

pub fn l2_normalize(vec: &mut [f64]) {
    let norm = vec.iter().map(|x| x * x).sum::<f64>().sqrt();
    if norm > 1e-12 {
        for x in vec.iter_mut() {
            *x /= norm;
        }
    }
}

pub fn sigmoid(x: f64) -> f64 {
    if x >= 0.0 {
        1.0 / (1.0 + (-x).exp())
    } else {
        let ex = x.exp();
        ex / (1.0 + ex)
    }
}

pub fn run_trained_sage(graph: &LoadedGraph, weights: &SageWeights) -> Result<SageOutput, SageError> {
    weights.validate()?;
    let n = graph.host_names.len();
    let agg_nbr = aggregate_neighbors_mean(&graph.host_names, &graph.edges, &graph.features);

    let mut embeddings = Vec::with_capacity(n);
    let mut probs = Vec::with_capacity(n);

    for r in 0..n {
        let mut concat_in = [0.0_f64; FEATURE_DIM * 2];
        for k in 0..FEATURE_DIM {
            concat_in[k] = graph.features.get(r, k);
            concat_in[FEATURE_DIM + k] = agg_nbr.get(r, k);
        }

        let mut emb = vec![0.0_f64; HIDDEN_DIM];
        for c in 0..HIDDEN_DIM {
            let mut acc = 0.0;
            for k in 0..(FEATURE_DIM * 2) {
                acc += concat_in[k] * weights.w_proj.get(k, c);
            }
            emb[c] = acc.max(0.0);
        }
        l2_normalize(&mut emb);

        let mut logit = weights.b_out;
        for c in 0..HIDDEN_DIM {
            logit += emb[c] * weights.w_out[c];
        }
        probs.push(sigmoid(logit));
        embeddings.push(emb);
    }

    Ok(SageOutput { embeddings, probs })
}

pub fn compute_metrics(labels: &[u8], probs: &[f64], threshold: f64) -> ClassificationMetrics {
    let (mut tp, mut fp, mut fn_count, mut tn) = (0usize, 0usize, 0usize, 0usize);
    for (&y, &p) in labels.iter().zip(probs.iter()) {
        let pred = p >= threshold;
        match (y >= 1, pred) {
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

pub async fn write_sage_embeddings_to_neo4j(
    neo: &Graph,
    host_names: &[String],
    output: &SageOutput,
    threshold: f64,
    batch_size: usize,
) -> Result<usize, SageError> {
    let mut rows: Vec<HashMap<String, BoltType>> = Vec::with_capacity(host_names.len());
    for i in 0..host_names.len() {
        let prob = output.probs[i];
        let mut m = HashMap::new();
        m.insert("name".to_string(), host_names[i].clone().into());
        m.insert("sage_emb".to_string(), output.embeddings[i].clone().into());
        m.insert("sage_prob".to_string(), prob.into());
        m.insert("sage_flagged".to_string(), (prob >= threshold).into());
        rows.push(m);
    }

    let mut written = 0usize;
    for chunk in rows.chunks(batch_size.max(1)) {
        neo.run(
            query(
                "UNWIND $rows AS row
                 MATCH (h:Host {name: row.name})
                 SET h.sage_emb = row.sage_emb,
                     h.sage_prob = row.sage_prob,
                     h.sage_flagged = row.sage_flagged",
            )
            .param("rows", chunk.to_vec()),
        )
        .await?;
        written += chunk.len();
    }
    Ok(written)
}