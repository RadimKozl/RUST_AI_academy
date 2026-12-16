# `gds_gnn_gcn` — Trained Graph Convolutional Network (GCN) for Enterprise Network Security

A modular Rust Graph Data Science (GDS) crate for training a **Graph Convolutional Network (GCN)** on enterprise network traffic, addressing class imbalance via weighted binary cross-entropy (`pos_weight`) and validation threshold tuning, exporting the trained parameters to **MLIR**, and evaluating classification performance on test traffic data.

## Overview

`gds_gnn_gcn` constructs a directed network flow graph (`petgraph::DiGraph<NetworkNode, FlowEdge>`), computes standardized, non-leaky topological and flow features per node, trains a single-layer GCN with symmetric degree normalization ($\tilde{D}^{-\frac{1}{2}} \tilde{A} \tilde{D}^{-\frac{1}{2}}$), exports the learned model into an MLIR module (`trained_gcn_model.mlir`), and evaluates precision, recall, F1, and confusion matrix counts on a held-out test set.

### Key Capabilities

- **Non-Leaky Feature Engineering (`prepare_dataset`)**: Extracts standardized (`z-score`) node features from undirected degree and flow telemetry—$\ln(1 + \deg(v))$, $\ln(1 + \text{flows}(v))$, $\ln(1 + \text{bytes}(v))$, $\ln(1 + \text{packets}(v))$, and $\text{syn\_ratio}(v)$—without leaking `Label` or attack flow counts into input features.
- **Imbalance-Aware GCN Training (`train_gcn_model`)**:
  - Applies symmetric neighborhood aggregation over $\tilde{\mathcal{N}}(v) = \mathcal{N}(v) \cup \{v\}$ with `ReLU` activation and a sigmoid linear readout head.
  - Uses positive-class weighting (`pos_weight` in weighted BCE) to handle severe class imbalance between attack-involved and normal nodes.
  - Tunes the classification decision threshold (`tune_threshold`) on the validation split to maximize F1.
- **MLIR Export (`TrainedGcnModel::to_mlir`, `save_mlir`)**: Serializes `in_dim`, `hidden_dim`, `pos_weight`, `best_threshold`, learned weights (`w_proj`, `w_out`, `b_out`), and a `func.func @gcn_node_logits` MLIR module to `trained_gcn_model.mlir`.
- **Test Set Evaluation (`evaluate_on_test_data`)**: Evaluates `Accuracy`, `Precision`, `Recall`, `F1`, confusion matrix counts (`TP`, `FP`, `TN`, `FN`), and ranked positive node predictions on test traffic data.

### Empirical Results (`hidden_dim = 10`, `epochs = 180`, `pos_weight = 25.00`, `threshold = 0.50`)

- **Validation (`val_ratio = 0.30`)**: `TrainLoss = 0.464284`, `ValLoss = 0.324832`, `TunedValAcc = 1.0000`, `TunedValF1 = 1.0000`.
- **Test Set (`510` Nodes)**: `Acc = 1.0000`, `Precision = 1.0000`, `Recall = 1.0000`, `F1 = 1.0000` (`TP = 8`, `FP = 0`, `TN = 502`, `FN = 0`), cleanly separating all 8 attack-involved nodes (`DB_Server`, `SIEM_Log`, `AD_Server`, `File_Server`, `Ext_Attacker`, `Public_Web_Server`, `WAF`, `VPN_ZTNA`) with zero false positives.

## Project Structure

```text
graph_datascience/
└── gds_gnn_gcn/
    ├── Cargo.toml
    ├── README.md
    ├── src/
    │   ├── lib.rs
    │   └── main.rs
    └── tests/
        └── gcn_train_tests.rs
```

## Configuration (`Cargo.toml`)

```toml
[package]
name = "gds_gnn_gcn"
version = "0.1.0"
edition = "2024"
authors = ["Radim Közl"]
description = "Weighted GCN training, threshold tuning, MLIR export, and test set evaluation"

[lib]
name = "gds_gnn_gcn"
path = "src/lib.rs"

[[bin]]
name = "gds_gnn_gcn"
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

## Getting Started

Run unit and integration tests:

```bash
cargo test
```

Run training, MLIR export, and test set evaluation:

```bash
cargo run
```

By default, `src/main.rs` loads training flows from `./data/enterprise_network_traffic_train.csv`, writes `trained_gcn_model.mlir` to the working directory, and evaluates against `enterprise_network_traffic_test.csv`.

## Library API Usage

```rust
use gds_gnn_gcn::{
    GcnTrainConfig, build_traffic_graph, evaluate_on_test_data, load_traffic_rows,
    prepare_dataset, render_gcn_report, render_test_eval_report, train_gcn_model,
};

fn run_gcn() -> anyhow::Result<()> {
    let train_rows = load_traffic_rows("./data/enterprise_network_traffic_train.csv")?;
    let train_graph = build_traffic_graph(&train_rows);
    let (train_x, train_y) = prepare_dataset(&train_graph, &train_rows);

    let cfg = GcnTrainConfig::default();
    let report = train_gcn_model(&train_graph, &train_x, &train_y, &cfg)?;
    println!("{}", render_gcn_report(&report));
    report.model.save_mlir("trained_gcn_model.mlir")?;

    let test_rows = load_traffic_rows("enterprise_network_traffic_test.csv")?;
    let test_graph = build_traffic_graph(&test_rows);
    let (test_x, test_y) = prepare_dataset(&test_graph, &test_rows);

    let eval = evaluate_on_test_data(&report.model, &test_graph, &test_x, &test_y)?;
    println!("{}", render_test_eval_report(&eval));
    Ok(())
}
```

## References

- Kipf, T. N., & Welling, M. (2017). *Semi-Supervised Classification with Graph Convolutional Networks*. [arXiv:1609.02907](https://arxiv.org/abs/1609.02907)
- MLIR Language Reference — [https://mlir.llvm.org/](https://mlir.llvm.org/)
- `petgraph` on crates.io — [https://crates.io/crates/petgraph](https://crates.io/crates/petgraph)

## Author

Radim Közl