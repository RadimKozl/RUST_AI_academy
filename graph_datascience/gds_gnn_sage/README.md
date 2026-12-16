# `gds_gnn_sage` — Trained GraphSAGE for Enterprise Network Security

A modular Rust Graph Data Science (GDS) crate for training an inductive **GraphSAGE** (mean aggregator with optional L2 normalization) classifier on enterprise network traffic, addressing class imbalance via weighted binary cross-entropy (`pos_weight`) and validation threshold tuning, exporting the trained parameters to **MLIR**, and evaluating classification performance on test traffic data.

## Overview

`gds_gnn_sage` constructs a directed network flow graph (`petgraph::DiGraph<NetworkNode, FlowEdge>`), computes standardized, non-leaky topological and flow features per node, concatenates self-features with mean-aggregated neighborhood features ($\operatorname{CONCAT}(x_v, \frac{1}{|\mathcal{N}(v)|} \sum_{u \in \mathcal{N}(v)} x_u)$), applies a `ReLU` projection with L2 normalization, exports the learned parameters into an MLIR module (`trained_sage_model.mlir`), and evaluates classification metrics on a held-out test set.

### Key Capabilities

* **Non-Leaky Feature Engineering (`prepare_dataset`)**: Extracts standardized (`z-score`) node features from undirected degree and flow telemetry—$\ln(1 + \deg(v))$, $\ln(1 + \text{flows}(v))$, $\ln(1 + \text{bytes}(v))$, $\ln(1 + \text{packets}(v))$, and $\text{syn\_ratio}(v)$—without leaking `Label` or attack flow counts into input features.
* **Imbalance-Aware GraphSAGE Training (`train_sage_model`)**:
  * Concatenates node self-representations with mean-pooled neighbor representations across $\mathcal{N}(v)$, followed by linear projection (`[2 * in_dim, hidden_dim]`), `ReLU`, L2 normalization, and a sigmoid classifier head.
  * Uses positive-class weighting (`pos_weight` in weighted BCE) to handle severe class imbalance between attack-involved and normal nodes.
  * Tunes the classification decision threshold (`tune_threshold`) on the validation split to maximize F1.
* **MLIR Export (`TrainedSageModel::to_mlir`, `save_mlir`)**: Serializes `in_dim`, `hidden_dim`, `normalize_l2`, `pos_weight`, `best_threshold`, learned weights (`w_proj`, `w_out`, `b_out`), and a `func.func @sage_node_logits` MLIR module to `trained_sage_model.mlir`.
* **Test Set Evaluation (`evaluate_on_test_data`)**: Evaluates `Accuracy`, `Precision`, `Recall`, `F1`, confusion matrix counts (`TP`, `FP`, `TN`, `FN`), and ranked positive node predictions on test traffic data.

### Empirical Results (`hidden_dim = 10`, `normalize_l2 = true`, `epochs = 180`, `pos_weight = 25.00`, `threshold = 0.50`)

* **Validation (`val_ratio = 0.30`)**: `TrainLoss = 0.251687`, `ValLoss = 0.281968`, `TunedValAcc = 0.9941`, `TunedValF1 = 0.8571`.
* **Test Set (`510` Nodes)**: `Acc = 0.9961`, `Precision = 0.8000`, `Recall = 1.0000`, `F1 = 0.8889` (`TP = 8`, `FP = 2`, `TN = 500`, `FN = 0`), capturing all 8 attack-involved nodes (`Ext_Attacker`, `Public_Web_Server`, `VPN_ZTNA`, `WAF`, `File_Server`, `AD_Server`, `DB_Server`, `SIEM_Log`).

## Project Structure

```text
graph_datascience/
└── gds_gnn_sage/
    ├── Cargo.toml
    ├── README.md
    ├── src/
    │   ├── lib.rs
    │   └── main.rs
    └── tests/
        └── sage_train_tests.rs
```

## Configuration (`Cargo.toml`)

```toml
[package]
name = "gds_gnn_sage"
version = "0.1.0"
edition = "2024"
authors = ["Radim Közl"]
description = "Weighted GraphSAGE training, threshold tuning, MLIR export, and test set evaluation"

[lib]
name = "gds_gnn_sage"
path = "src/lib.rs"

[[bin]]
name = "gds_gnn_sage"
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

By default, `src/main.rs` loads training flows from `./data/enterprise_network_traffic_train.csv`, writes `trained_sage_model.mlir` to the working directory, and evaluates against `enterprise_network_traffic_test.csv`.

## Library API Usage

```rust
use gds_gnn_sage::{
    SageTrainConfig, build_traffic_graph, evaluate_on_test_data, load_traffic_rows,
    prepare_dataset, render_sage_report, render_test_eval_report, train_sage_model,
};

fn run_sage() -> anyhow::Result<()> {
    let train_rows = load_traffic_rows("./data/enterprise_network_traffic_train.csv")?;
    let train_graph = build_traffic_graph(&train_rows);
    let (train_x, train_y) = prepare_dataset(&train_graph, &train_rows);

    let cfg = SageTrainConfig::default();
    let report = train_sage_model(&train_graph, &train_x, &train_y, &cfg)?;
    println!("{}", render_sage_report(&report));
    report.model.save_mlir("trained_sage_model.mlir")?;

    let test_rows = load_traffic_rows("enterprise_network_traffic_test.csv")?;
    let test_graph = build_traffic_graph(&test_rows);
    let (test_x, test_y) = prepare_dataset(&test_graph, &test_rows);

    let eval = evaluate_on_test_data(&report.model, &test_graph, &test_x, &test_y)?;
    println!("{}", render_test_eval_report(&eval));
    Ok(())
}
```

## References

* Hamilton, W. L., Ying, R., & Leskovec, J. (2017). *Inductive Representation Learning on Large Graphs*. [arXiv:1706.02216](https://arxiv.org/abs/1706.02216)
* MLIR Language Reference — <https://mlir.llvm.org/>
* `petgraph` on crates.io — <https://crates.io/crates/petgraph>

## Author

Radim Közl