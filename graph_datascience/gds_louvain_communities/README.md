# `gds_louvain_communities`

Hierarchical **Louvain Modularity Community Detection** library and CLI in Rust (`edition = "2024"`) built on `petgraph` and `plotters` to uncover macro-level communication clusters and attack concentrations in enterprise network traffic graphs.

## Overview

`gds_louvain_communities` ingests network flow CSV records (`Src_Node`, `Dst_Node`, `Fwd_Bytes`, `Bwd_Bytes`, `Label`), aggregates directed traffic into a `petgraph::DiGraph<NetworkNode, FlowEdge>`, symmetrizes pairwise interaction weights, and optimizes modularity ($Q$) through iterative local node moving and hierarchical super-node aggregation.

In enterprise security and network traffic analytics, Louvain partitioning contrasts normal behavioral clusters against targeted attack subgraphs:

* **Flow-Based Partitioning (`FlowCount`):** Separates the 510-node enterprise network into two major communities ($Q = 0.246420$ across 3 aggregation levels): a 349-node client/guest cluster (`53,904` flows, `0` attacks) and a 161-node core infrastructure & server cluster (`32,237` flows, `794` attacks).
* **Attack-Based Partitioning (`AttackCount`):** Concentrates all `794` attack flows into a single 8-node core cluster (`AD_Server`, `DB_Server`, `Ext_Attacker`, `File_Server`, `Public_Web_Server`, etc.), while leaving the remaining `502` uninvolved hosts as singletons ($Q = 0.000000$).

## Key Features

* **Two-Phase Louvain Optimization:**
  1. **Local Moving Phase:** Iteratively reassigns nodes to neighboring communities to maximize modularity gain $\Delta Q$, compacting partition indices after each sweep.
  2. **Graph Aggregation Phase:** Coarsens detected communities into super-nodes with aggregated self-loops and inter-community edges until convergence or `max_passes`.
* **Customizable Weight Profiles (`LouvainWeightBy`):** Supports `FlowCount`, `TotalBytes`, and `AttackCount`.
* **Resolution Tuning ($\gamma$):** Configurable `resolution` parameter (`1.0` for standard Newman–Girvan modularity) with validation (`resolution > 0.0`).
* **Deterministic Ordering & Rich Metrics:** Ranks communities by size and reports `rank`, `community_id`, `size`, `internal_weight`, `attack_flows`, `total_flows`, and `sample_members`.
* **Text Reports & PNG Charts:** Generates formatted console/file reports (`render_louvain_report`, `write_louvain_report_file`) and `plotters` bar charts (`write_louvain_chart`).

## Mathematical Formulation

Given symmetric edge weights $A_{ij}$ between nodes $i$ and $j$, weighted node degree $k_i = \sum_j A_{ij}$, total edge weight $m = \frac{1}{2} \sum_{i,j} A_{ij}$, and resolution parameter $\gamma > 0$, modularity $Q$ is defined as:

$$
Q = \frac{1}{2m} \sum_{i,j} \left[ A_{ij} - \gamma \frac{k_i k_j}{2m} \right] \delta(c_i, c_j)
$$

During the local moving phase, the modularity change $\Delta Q$ for moving node $i$ into candidate community $C$ is evaluated via:

$$
\Delta Q = \left[ \frac{\sum_{\text{in}} + 2 k_{i,\text{in}}}{2m} - \gamma \left( \frac{\sum_{\text{tot}} + k_i}{2m} \right)^2 \right] - \left[ \frac{\sum_{\text{in}}}{2m} - \gamma \left( \frac{\sum_{\text{tot}}}{2m} \right)^2 - \gamma \left( \frac{k_i}{2m} \right)^2 \right]
$$

## Project Structure

```text
gds_louvain_communities/
├── Cargo.toml                  # Package manifest and dependencies
├── README.md                   # Module documentation
├── src/
│   ├── lib.rs                  # CSV loader, symmetric matrix builder, Louvain engine, report & PNG chart exporters
│   └── main.rs                 # CLI runner for FlowCount and AttackCount community detection
└── tests/
    └── louvain_tests.rs        # Integration tests for cluster separation and config validation
```

### Dependencies

* `anyhow` (`1.0`) — Contextual error propagation in `src/main.rs`
* `thiserror` (`2.0`) — Typed `LouvainError` variants in `src/lib.rs`
* `csv` (`1.3`) & `serde` (`1.0`) — CSV parsing for `Src_Node`, `Dst_Node`, `Fwd_Bytes`, `Bwd_Bytes`, and `Label`
* `petgraph` (`0.8`) & `rustworkx-core` (`0.18`) — Directed graph representation and GDS ecosystem support
* `plotters` (`0.3`) — PNG bar chart rendering
* `tempfile` (`3.10`, dev) — Temporary file test support

## Getting Started

### Prerequisites

* Rust toolchain supporting `edition = "2024"` and `cargo`
* Dataset available at `./data/enterprise_network_traffic_dirty_test.csv` (or update `csv_path` in `src/main.rs`)

### Run Tests

```bash
cargo test
```

### Run the CLI

```bash
cargo run
```

`src/main.rs` executes two Louvain configurations (`gamma = 1.0`, `max_passes = 10`, `max_local_sweeps = 50`, `min_gain = 1e-7`) over the `510`-node enterprise traffic graph:

1. **Flow-Weighted Communities (`LouvainWeightBy::FlowCount`):** Produces 2 communities across 3 hierarchical levels with modularity $Q = 0.246420$.
2. **Attack-Weighted Communities (`LouvainWeightBy::AttackCount`):** Produces 503 communities across 2 levels with modularity $Q = 0.000000$, isolating the 8-node core attack cluster (`794` attack flows).

### Generated Artifacts

* `louvain_flows.txt` — Top 25 communities for `FlowCount` weighting
* `louvain_attacks.txt` — Top 25 communities for `AttackCount` weighting
* `louvain_flows_top10.png` — Bar chart of top communities by node count (`FlowCount`)
* `louvain_attacks_top10.png` — Bar chart of top 10 communities by node count (`AttackCount`)

## Library API Usage

```rust
use gds_louvain_communities::{
    LouvainConfig, LouvainWeightBy, build_traffic_graph, compute_louvain, load_traffic_rows,
    render_louvain_report,
};

fn run_louvain() -> anyhow::Result<()> {
    let rows = load_traffic_rows(
        "../gds_community_detection/data/enterprise_network_traffic_dirty_test.csv",
    )?;
    let graph = build_traffic_graph(&rows);

    let cfg = LouvainConfig {
        weight_by: LouvainWeightBy::FlowCount,
        resolution: 1.0,
        max_passes: 10,
        max_local_sweeps: 50,
        min_gain: 1e-7,
    };

    let report = compute_louvain(&graph, &cfg)?;
    println!("{}", render_louvain_report(&report, 10));
    Ok(())
}
```

## Author

Radim Közl