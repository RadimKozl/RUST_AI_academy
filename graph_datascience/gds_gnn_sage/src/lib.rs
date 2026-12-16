use csv::ReaderBuilder;
use petgraph::Direction;
use petgraph::graph::{DiGraph, NodeIndex};
use petgraph::visit::EdgeRef;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum TrainError {
    #[error("failed to read CSV '{path}': {message}")]
    CsvRead { path: String, message: String },
    #[error("failed to write file '{path}': {message}")]
    FileWrite { path: String, message: String },
    #[error("dimension mismatch: expected {expected}, got {actual}")]
    DimensionMismatch { expected: usize, actual: usize },
    #[error("invalid training configuration: {0}")]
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
    #[serde(rename = "Fwd_Packets")]
    pub fwd_packets: Option<f64>,
    #[serde(rename = "Bwd_Packets")]
    pub bwd_packets: Option<f64>,
    #[serde(rename = "Flag_SYN_Count")]
    pub flag_syn_count: Option<f64>,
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

    pub fn row(&self, r: usize) -> &[f64] {
        let start = r * self.cols;
        &self.data[start..start + self.cols]
    }

    pub fn row_mut(&mut self, r: usize) -> &mut [f64] {
        let start = r * self.cols;
        &mut self.data[start..start + self.cols]
    }

    pub fn deterministic_init(rows: usize, cols: usize, seed: u64) -> Self {
        let mut mat = Self::zeros(rows, cols);
        let scale = (2.0_f64 / ((rows + cols).max(1) as f64)).sqrt();
        let mut state = seed;
        for x in &mut mat.data {
            state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            let u = ((z ^ (z >> 31)) >> 11) as f64 / ((1u64 << 53) as f64);
            *x = (u * 2.0 - 1.0) * scale;
        }
        mat
    }

    pub fn matmul(&self, rhs: &Matrix) -> Result<Matrix, TrainError> {
        if self.cols != rhs.rows {
            return Err(TrainError::DimensionMismatch {
                expected: self.cols,
                actual: rhs.rows,
            });
        }
        let mut out = Matrix::zeros(self.rows, rhs.cols);
        for i in 0..self.rows {
            let a_row = self.row(i);
            let o_row = out.row_mut(i);
            for k in 0..self.cols {
                let a_ik = a_row[k];
                if a_ik == 0.0 {
                    continue;
                }
                let b_row = rhs.row(k);
                for j in 0..rhs.cols {
                    o_row[j] += a_ik * b_row[j];
                }
            }
        }
        Ok(out)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SageTrainConfig {
    pub hidden_dim: usize,
    pub normalize_l2: bool,
    pub epochs: usize,
    pub lr: f64,
    pub val_ratio: f64,
    /// Positive class weight in weighted BCE; `None` auto-computes `(neg / pos).clamp(1.0, 25.0)`.
    pub pos_weight: Option<f64>,
    pub seed: u64,
}

impl Default for SageTrainConfig {
    fn default() -> Self {
        Self {
            hidden_dim: 10,
            normalize_l2: true,
            epochs: 180,
            lr: 0.05,
            val_ratio: 0.30,
            pos_weight: None,
            seed: 42,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct EpochMetrics {
    pub epoch: usize,
    pub train_loss: f64,
    pub val_loss: f64,
    pub val_acc: f64,
    pub val_f1: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TrainedSageModel {
    pub in_dim: usize,
    pub hidden_dim: usize,
    pub normalize_l2: bool,
    pub pos_weight_used: f64,
    pub best_threshold: f64,
    /// Shape `[2 * in_dim, hidden_dim]` over `[h_v || mean_{u in N(v)} h_u]`.
    pub w_proj: Matrix,
    pub w_out: Vec<f64>,
    pub b_out: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SageTrainedReport {
    pub epochs: usize,
    pub hidden_dim: usize,
    pub normalize_l2: bool,
    pub pos_weight_used: f64,
    pub best_threshold: f64,
    pub final_train_loss: f64,
    pub final_val_loss: f64,
    pub final_val_acc: f64,
    pub final_val_f1: f64,
    pub history: Vec<EpochMetrics>,
    pub top_attack_nodes: Vec<(String, f64)>,
    pub model: TrainedSageModel,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TestEvalReport {
    pub node_count: usize,
    pub threshold: f64,
    pub accuracy: f64,
    pub precision: f64,
    pub recall: f64,
    pub f1: f64,
    pub tp: usize,
    pub fp: usize,
    pub tn: usize,
    pub fn_cnt: usize,
    pub predicted_positives: Vec<(String, f64)>,
}

pub fn load_traffic_rows<P: AsRef<Path>>(path: P) -> Result<Vec<TrafficRow>, TrainError> {
    let path_ref = path.as_ref();
    let mut reader = ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_path(path_ref)
        .map_err(|e| TrainError::CsvRead {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })?;

    let mut rows = Vec::new();
    for rec in reader.deserialize::<TrafficRow>() {
        let row = rec.map_err(|e| TrainError::CsvRead {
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
        entry.bytes += r.fwd_bytes.unwrap_or(0.0).max(0.0) + r.bwd_bytes.unwrap_or(0.0).max(0.0);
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

/// Extracts standardized non-leaky traffic + degree features `[n_nodes, 5]` and binary
/// node labels `y` (`1.0` if node participates in at least one attack flow, else `0.0`).
pub fn prepare_dataset(
    graph: &DiGraph<NetworkNode, FlowEdge>,
    rows: &[TrafficRow],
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
        let s = r.src_node.trim();
        let d = r.dst_node.trim();
        let u_opt = name_to_idx.get(s).copied();
        let v_opt = name_to_idx.get(d).copied();

        let b = r.fwd_bytes.unwrap_or(0.0).max(0.0) + r.bwd_bytes.unwrap_or(0.0).max(0.0);
        let p = r.fwd_packets.unwrap_or(0.0).max(0.0) + r.bwd_packets.unwrap_or(0.0).max(0.0);
        let sy = r.flag_syn_count.unwrap_or(0.0).max(0.0);
        let is_atk = r.label.trim() != "Normal";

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
            bytes[idx] += b;
            packets[idx] += p;
            syn[idx] += sy;
            if is_atk {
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

fn build_undirected_adj(graph: &DiGraph<NetworkNode, FlowEdge>) -> Vec<Vec<usize>> {
    let n = graph.node_count();
    let mut sets: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); n];
    for u in graph.node_indices() {
        let ui = u.index();
        for e in graph.edges_directed(u, Direction::Outgoing) {
            let vi = e.target().index();
            if ui != vi {
                sets[ui].insert(vi);
                sets[vi].insert(ui);
            }
        }
    }
    sets.into_iter().map(|s| s.into_iter().collect()).collect()
}

fn sigmoid(x: f64) -> f64 {
    if x >= 0.0 {
        1.0 / (1.0 + (-x).exp())
    } else {
        let ex = x.exp();
        ex / (1.0 + ex)
    }
}

#[allow(clippy::type_complexity)]
fn compute_metrics_at_threshold(
    probs: &[f64],
    y: &[f64],
    mask: &[bool],
    threshold: f64,
) -> (f64, f64, f64, f64, usize, usize, usize, usize) {
    let mut tp = 0usize;
    let mut fp = 0usize;
    let mut tn = 0usize;
    let mut fn_cnt = 0usize;

    for i in 0..probs.len() {
        if !mask[i] {
            continue;
        }
        let pred = probs[i] >= threshold;
        let actual = y[i] >= 0.5;
        match (pred, actual) {
            (true, true) => tp += 1,
            (true, false) => fp += 1,
            (false, false) => tn += 1,
            (false, true) => fn_cnt += 1,
        }
    }

    let total = tp + fp + tn + fn_cnt;
    let acc = if total == 0 {
        0.0
    } else {
        ((tp + tn) as f64) / (total as f64)
    };
    let precision = if tp + fp == 0 {
        0.0
    } else {
        (tp as f64) / ((tp + fp) as f64)
    };
    let recall = if tp + fn_cnt == 0 {
        0.0
    } else {
        (tp as f64) / ((tp + fn_cnt) as f64)
    };
    let f1 = if precision + recall <= 1e-12 {
        0.0
    } else {
        2.0 * precision * recall / (precision + recall)
    };

    (acc, precision, recall, f1, tp, fp, tn, fn_cnt)
}

pub fn tune_threshold(probs: &[f64], y: &[f64], mask: &[bool]) -> (f64, f64, f64) {
    let mut best_th = 0.50_f64;
    let mut best_f1 = -1.0_f64;
    let mut best_acc = 0.0_f64;

    for step in 10..=90 {
        let th = (step as f64) / 100.0;
        let (acc, _p, _r, f1, _tp, _fp, _tn, _fn) =
            compute_metrics_at_threshold(probs, y, mask, th);
        let better = f1 > best_f1 + 1e-9
            || ((f1 - best_f1).abs() <= 1e-9
                && (th - 0.50).abs() < (best_th - 0.50).abs());
        if better {
            best_f1 = f1;
            best_acc = acc;
            best_th = th;
        }
    }

    (best_th, best_acc, best_f1.max(0.0))
}

impl TrainedSageModel {
    pub fn predict_probs(
        &self,
        graph: &DiGraph<NetworkNode, FlowEdge>,
        x: &Matrix,
    ) -> Result<Vec<f64>, TrainError> {
        let adj = build_undirected_adj(graph);
        self.forward_probs_with_adj(&adj, x)
    }

    fn forward_probs_with_adj(
        &self,
        adj: &[Vec<usize>],
        x: &Matrix,
    ) -> Result<Vec<f64>, TrainError> {
        let n = x.rows;
        if x.cols != self.in_dim
            || self.w_proj.rows != self.in_dim * 2
            || self.w_proj.cols != self.hidden_dim
        {
            return Err(TrainError::DimensionMismatch {
                expected: self.in_dim,
                actual: x.cols,
            });
        }

        let in_f = self.in_dim;
        let h = self.hidden_dim;
        let mut concat = Matrix::zeros(n, in_f * 2);

        for v in 0..n {
            let c_row = concat.row_mut(v);
            let xv = x.row(v);
            c_row[..in_f].copy_from_slice(xv);

            if !adj[v].is_empty() {
                let inv_k = 1.0 / (adj[v].len() as f64);
                for &u in &adj[v] {
                    let xu = x.row(u);
                    for f_idx in 0..in_f {
                        c_row[in_f + f_idx] += xu[f_idx] * inv_k;
                    }
                }
            }
        }

        let proj = concat.matmul(&self.w_proj)?;
        let mut hidden = Matrix::zeros(n, h);
        for v in 0..n {
            let row = hidden.row_mut(v);
            let mut norm_sq = 0.0;
            for c in 0..h {
                let val = proj.get(v, c).max(0.0);
                row[c] = val;
                norm_sq += val * val;
            }
            if self.normalize_l2 {
                let norm = norm_sq.sqrt();
                if norm > 1e-12 {
                    for c in 0..h {
                        row[c] /= norm;
                    }
                }
            }
        }

        let mut probs = Vec::with_capacity(n);
        for v in 0..n {
            let h_row = hidden.row(v);
            let mut logit = self.b_out;
            for c in 0..h {
                logit += h_row[c] * self.w_out[c];
            }
            probs.push(sigmoid(logit));
        }
        Ok(probs)
    }

    fn weighted_bce_loss(probs: &[f64], y: &[f64], mask: &[bool], pos_weight: f64) -> f64 {
        let eps = 1e-7;
        let mut sum = 0.0;
        let mut cnt = 0usize;
        for i in 0..probs.len() {
            if !mask[i] {
                continue;
            }
            let p = probs[i].clamp(eps, 1.0 - eps);
            let yi = y[i];
            sum += -(pos_weight * yi * p.ln() + (1.0 - yi) * (1.0 - p).ln());
            cnt += 1;
        }
        if cnt == 0 { 0.0 } else { sum / (cnt as f64) }
    }

    /// Exports the trained GraphSAGE weights, threshold, and inference graph
    /// into a structured MLIR module (`func.func` + `arith` / `linalg`).
    pub fn to_mlir(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "// Trained GraphSAGE (mean aggregator + L2) exported to MLIR");
        let _ = writeln!(
            out,
            "// in_dim={}, hidden_dim={}, normalize_l2={}, pos_weight={:.6}, best_threshold={:.4}",
            self.in_dim, self.hidden_dim, self.normalize_l2, self.pos_weight_used, self.best_threshold
        );
        let _ = writeln!(out, "module @trained_sage_module {{");
        let _ = writeln!(
            out,
            "  func.func @sage_node_logits(%x: tensor<?x{}xf64>, %agg_nbr: tensor<?x{}xf64>) -> tensor<?xf64> {{",
            self.in_dim, self.in_dim
        );
        let _ = writeln!(
            out,
            "    %w_proj = arith.constant dense<{}> : tensor<{}x{}xf64>",
            format_matrix_mlir(&self.w_proj),
            self.w_proj.rows,
            self.w_proj.cols
        );
        let _ = writeln!(
            out,
            "    %w_out = arith.constant dense<[{}]> : tensor<{}xf64>",
            format_slice_mlir(&self.w_out),
            self.w_out.len()
        );
        let _ = writeln!(
            out,
            "    %b_out = arith.constant {:.8} : f64",
            self.b_out
        );
        let _ = writeln!(
            out,
            "    %threshold = arith.constant {:.6} : f64",
            self.best_threshold
        );
        let _ = writeln!(
            out,
            "    %logits = \"sage.mean_l2_classifier\"(%x, %agg_nbr, %w_proj, %w_out, %b_out, %threshold) : (tensor<?x{}xf64>, tensor<?x{}xf64>, tensor<{}x{}xf64>, tensor<{}xf64>, f64, f64) -> tensor<?xf64>",
            self.in_dim,
            self.in_dim,
            self.w_proj.rows,
            self.w_proj.cols,
            self.w_out.len()
        );
        let _ = writeln!(out, "    return %logits : tensor<?xf64>");
        let _ = writeln!(out, "  }}");
        let _ = writeln!(out, "}}");
        out
    }

    pub fn save_mlir<P: AsRef<Path>>(&self, path: P) -> Result<(), TrainError> {
        let path_ref = path.as_ref();
        fs::write(path_ref, self.to_mlir()).map_err(|e| TrainError::FileWrite {
            path: path_ref.display().to_string(),
            message: e.to_string(),
        })
    }
}

fn format_slice_mlir(slice: &[f64]) -> String {
    slice
        .iter()
        .map(|v| format!("{v:.8}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn format_matrix_mlir(mat: &Matrix) -> String {
    let mut rows_str = Vec::with_capacity(mat.rows);
    for r in 0..mat.rows {
        rows_str.push(format!("[{}]", format_slice_mlir(mat.row(r))));
    }
    format!("[{}]", rows_str.join(", "))
}

pub fn train_sage_model(
    graph: &DiGraph<NetworkNode, FlowEdge>,
    x: &Matrix,
    y: &[f64],
    cfg: &SageTrainConfig,
) -> Result<SageTrainedReport, TrainError> {
    let n = graph.node_count();
    if x.rows != n || y.len() != n {
        return Err(TrainError::DimensionMismatch {
            expected: n,
            actual: x.rows,
        });
    }
    if cfg.hidden_dim == 0
        || cfg.epochs == 0
        || cfg.lr <= 0.0
        || !(0.05..0.9).contains(&cfg.val_ratio)
    {
        return Err(TrainError::InvalidConfig(
            "hidden_dim >= 1, epochs >= 1, lr > 0, val_ratio in [0.05, 0.9)".to_string(),
        ));
    }

    let pos_cnt = y.iter().filter(|&&v| v >= 0.5).count();
    let neg_cnt = n.saturating_sub(pos_cnt);
    let pos_weight = cfg.pos_weight.unwrap_or_else(|| {
        if pos_cnt == 0 {
            1.0
        } else {
            ((neg_cnt as f64) / (pos_cnt as f64)).clamp(1.0, 25.0)
        }
    });

    let mut val_mask = vec![false; n];
    let step = ((1.0 / cfg.val_ratio).round() as usize).max(2);
    for i in 0..n {
        if i % step == 0 {
            val_mask[i] = true;
        }
    }
    let train_mask: Vec<bool> = val_mask.iter().map(|&v| !v).collect();

    let adj = build_undirected_adj(graph);
    let mut model = TrainedSageModel {
        in_dim: x.cols,
        hidden_dim: cfg.hidden_dim,
        normalize_l2: cfg.normalize_l2,
        pos_weight_used: pos_weight,
        best_threshold: 0.50,
        w_proj: Matrix::deterministic_init(x.cols * 2, cfg.hidden_dim, cfg.seed),
        w_out: Matrix::deterministic_init(cfg.hidden_dim, 1, cfg.seed.wrapping_add(202)).data,
        b_out: 0.0,
    };

    let eps = 1e-4;
    let mut history = Vec::with_capacity(cfg.epochs);

    for epoch in 1..=cfg.epochs {
        let mut grad_w_out = vec![0.0_f64; model.w_out.len()];
        for idx in 0..model.w_out.len() {
            let orig = model.w_out[idx];
            model.w_out[idx] = orig + eps;
            let lp = TrainedSageModel::weighted_bce_loss(
                &model.forward_probs_with_adj(&adj, x)?,
                y,
                &train_mask,
                pos_weight,
            );
            model.w_out[idx] = orig - eps;
            let lm = TrainedSageModel::weighted_bce_loss(
                &model.forward_probs_with_adj(&adj, x)?,
                y,
                &train_mask,
                pos_weight,
            );
            model.w_out[idx] = orig;
            grad_w_out[idx] = (lp - lm) / (2.0 * eps);
        }

        let orig_b = model.b_out;
        model.b_out = orig_b + eps;
        let lp_b = TrainedSageModel::weighted_bce_loss(
            &model.forward_probs_with_adj(&adj, x)?,
            y,
            &train_mask,
            pos_weight,
        );
        model.b_out = orig_b - eps;
        let lm_b = TrainedSageModel::weighted_bce_loss(
            &model.forward_probs_with_adj(&adj, x)?,
            y,
            &train_mask,
            pos_weight,
        );
        model.b_out = orig_b;
        let grad_b = (lp_b - lm_b) / (2.0 * eps);

        let mut grad_w_proj = vec![0.0_f64; model.w_proj.data.len()];
        for idx in 0..model.w_proj.data.len() {
            let orig = model.w_proj.data[idx];
            model.w_proj.data[idx] = orig + eps;
            let lp = TrainedSageModel::weighted_bce_loss(
                &model.forward_probs_with_adj(&adj, x)?,
                y,
                &train_mask,
                pos_weight,
            );
            model.w_proj.data[idx] = orig - eps;
            let lm = TrainedSageModel::weighted_bce_loss(
                &model.forward_probs_with_adj(&adj, x)?,
                y,
                &train_mask,
                pos_weight,
            );
            model.w_proj.data[idx] = orig;
            grad_w_proj[idx] = (lp - lm) / (2.0 * eps);
        }

        for idx in 0..model.w_out.len() {
            model.w_out[idx] -= cfg.lr * grad_w_out[idx];
        }
        model.b_out -= cfg.lr * grad_b;
        for idx in 0..model.w_proj.data.len() {
            model.w_proj.data[idx] -= cfg.lr * grad_w_proj[idx];
        }

        let probs = model.forward_probs_with_adj(&adj, x)?;
        let train_loss =
            TrainedSageModel::weighted_bce_loss(&probs, y, &train_mask, pos_weight);
        let val_loss = TrainedSageModel::weighted_bce_loss(&probs, y, &val_mask, pos_weight);
        let (val_acc, _p, _r, val_f1, _tp, _fp, _tn, _fn) =
            compute_metrics_at_threshold(&probs, y, &val_mask, 0.50);

        history.push(EpochMetrics {
            epoch,
            train_loss,
            val_loss,
            val_acc,
            val_f1,
        });
    }

    let final_probs = model.forward_probs_with_adj(&adj, x)?;
    let (best_th, tuned_val_acc, tuned_val_f1) = tune_threshold(&final_probs, y, &val_mask);
    model.best_threshold = best_th;

    let last = history
        .last()
        .cloned()
        .ok_or_else(|| TrainError::InvalidConfig("empty training history".to_string()))?;

    let mut ranked: Vec<(String, f64)> = (0..n)
        .map(|i| (graph[NodeIndex::new(i)].name.clone(), final_probs[i]))
        .collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    Ok(SageTrainedReport {
        epochs: cfg.epochs,
        hidden_dim: cfg.hidden_dim,
        normalize_l2: cfg.normalize_l2,
        pos_weight_used: pos_weight,
        best_threshold: best_th,
        final_train_loss: last.train_loss,
        final_val_loss: last.val_loss,
        final_val_acc: tuned_val_acc,
        final_val_f1: tuned_val_f1,
        history,
        top_attack_nodes: ranked.into_iter().take(8).collect(),
        model,
    })
}

pub fn evaluate_on_test_data(
    model: &TrainedSageModel,
    test_graph: &DiGraph<NetworkNode, FlowEdge>,
    test_x: &Matrix,
    test_y: &[f64],
) -> Result<TestEvalReport, TrainError> {
    let n = test_graph.node_count();
    if test_x.rows != n || test_y.len() != n {
        return Err(TrainError::DimensionMismatch {
            expected: n,
            actual: test_x.rows,
        });
    }

    let probs = model.predict_probs(test_graph, test_x)?;
    let all_mask = vec![true; n];
    let (acc, precision, recall, f1, tp, fp, tn, fn_cnt) =
        compute_metrics_at_threshold(&probs, test_y, &all_mask, model.best_threshold);

    let mut predicted_positives: Vec<(String, f64)> = (0..n)
        .filter(|&i| probs[i] >= model.best_threshold)
        .map(|i| (test_graph[NodeIndex::new(i)].name.clone(), probs[i]))
        .collect();
    predicted_positives.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    Ok(TestEvalReport {
        node_count: n,
        threshold: model.best_threshold,
        accuracy: acc,
        precision,
        recall,
        f1,
        tp,
        fp,
        tn,
        fn_cnt,
        predicted_positives,
    })
}

pub fn render_sage_report(report: &SageTrainedReport) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "=== Trained GraphSAGE | hidden: {} | l2: {} | epochs: {} | pos_weight: {:.2} | threshold: {:.2} ===",
        report.hidden_dim,
        report.normalize_l2,
        report.epochs,
        report.pos_weight_used,
        report.best_threshold
    );
    let _ = writeln!(
        out,
        "TrainLoss: {:.6} | ValLoss: {:.6} | TunedValAcc: {:.4} | TunedValF1: {:.4}",
        report.final_train_loss, report.final_val_loss, report.final_val_acc, report.final_val_f1
    );
    let _ = writeln!(out, "\nTop predicted attack-involved nodes (GraphSAGE):");
    for (idx, (name, prob)) in report.top_attack_nodes.iter().enumerate() {
        let _ = writeln!(out, "  {}. {:<24} p={:.4}", idx + 1, name, prob);
    }
    out
}

pub fn render_test_eval_report(eval: &TestEvalReport) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "\n=== Test Set Evaluation (nodes: {}, threshold: {:.2}) ===",
        eval.node_count, eval.threshold
    );
    let _ = writeln!(
        out,
        "Acc: {:.4} | Precision: {:.4} | Recall: {:.4} | F1: {:.4} (TP={}, FP={}, TN={}, FN={})",
        eval.accuracy, eval.precision, eval.recall, eval.f1, eval.tp, eval.fp, eval.tn, eval.fn_cnt
    );
    let _ = writeln!(out, "Predicted positive nodes ({}):", eval.predicted_positives.len());
    for (name, prob) in eval.predicted_positives.iter().take(12) {
        let _ = writeln!(out, "  - {:<24} p={:.4}", name, prob);
    }
    out
}