# `gds_gnn_gat` — Trained Graph Attention Network (GAT) for Enterprise Network Security

A modular Rust Graph Data Science (GDS) crate for training a **Graph Attention Network (GAT)** on enterprise network traffic, handling severe class imbalance via weighted binary cross-entropy (`pos_weight`) and validation threshold tuning, exporting the trained model to **MLIR**, and evaluating it on test traffic data.

## Overview

In enterprise network traffic graphs, nodes participating in or affected by attack flows represent a small minority compared to normal hosts and devices. `gds_gnn_gat` builds a directed flow graph (`petgraph::DiGraph`), extracts standardized, non-leaky topological and flow features per node, trains a single-head GAT classifier with attention weights $\alpha_{vu}$, exports the trained parameters into an MLIR module (`trained_gat_model.mlir`), and evaluates classification performance on a test dataset.

### Key Capabilities

- **Non-Leaky Feature Engineering (`prepare_dataset`)**: Computes standardized node features from undirected degree and aggregated flow telemetry ($\ln(1 + \deg)$, $\ln(1 + \text{flows})$, $\ln(1 + \text{bytes})$, $\ln(1 + \text{packets})$, and SYN ratio) without leaking `Label` or attack ratios into input features.
- **Imbalance-Aware GAT Training (`train_gat_model`)**:
  - Attention scores over closed neighborhoods $\mathcal{N}(v) \cup \{v\}$ using `LeakyReLU` and softmax normalization.
  - Weighted binary cross-entropy (`pos_weight`) to counter class imbalance between attack-involved and normal nodes.
  - Validation threshold tuning (`tune_threshold`) to maximize F1 rather than relying solely on a fixed `0.50` cutoff.
- **MLIR Export (`TrainedGatModel::to_mlir` / `save_mlir`)**: Serializes `in_dim`, `hidden_dim`, `negative_slope`, `pos_weight`, `best_threshold`, learned weights (`w_proj`, `attn_vec`, `w_out`, `b_out`), and a `func.func @gat_node_logits` MLIR module.
- **Test Set Evaluation (`evaluate_on_test_data`)**: Computes `Accuracy`, `Precision`, `Recall`, `F1`, confusion matrix counts (`TP`, `FP`, `TN`, `FN`), and ranked positive node predictions.

## Project Structure

```text
graph_datascience/
└── gds_gnn_gat/
    ├── Cargo.toml
    ├── src/
    │   ├── lib.rs
    │   └── main.rs
    └── tests/
        └── gat_train_tests.rs
```

## Configuration (Cargo.toml)

```toml
[package]
name = "gds_gnn_gat"
version = "0.1.0"
edition = "2024"
authors = ["Radim Közl"]
description = "Weighted GAT training, threshold tuning, MLIR export, and test set evaluation"

[lib]
name = "gds_gnn_gat"
path = "src/lib.rs"

[[bin]]
name = "gds_gnn_gat"
path = "src/main.rs"

[dependencies]
anyhow = "1.0"
csv = "1.3"
petgraph = "0.8"
serde = { version = "1.0", features = ["derive"] }
thiserror = "2.0"

[dev-dependencies]
tempfile = "3.10"
```

## Usage

Run unit and integration tests:

```bash
cargo test
```

Run training, MLIR export, and test set evaluation:

```bash
cargo run
```

By default, `src/main.rs` loads training flows from `./data/enterprise_network_traffic_train.csv`, writes `trained_gat_model.mlir` in the crate working directory, and evaluates against `./data/enterprise_network_traffic_test.csv` (adjust paths in `src/main.rs` if your CSV files reside elsewhere).

## Error Handling & Types

- `TrainError`: Explicit error variants (`CsvRead`, `FileWrite`, `DimensionMismatch`, `InvalidConfig`) implemented with `thiserror`.
- `GatTrainConfig`: Configures `hidden_dim`, `negative_slope`, `epochs`, `lr`, `val_ratio`, optional `pos_weight`, and `seed`.
- `GatTrainedReport` & `TestEvalReport`: Structured training history, tuned threshold, top-ranked nodes, and test classification metrics.

## References

- Veličković et al. (2018), Graph Attention Networks — [arXiv:1710.10903](https://arxiv.org/abs/1710.10903)
- MLIR Documentation — [https://mlir.llvm.org/](https://mlir.llvm.org/)
- petgraph on crates.io — [https://crates.io/crates/petgraph](https://crates.io/crates/petgraph)