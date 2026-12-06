# `gds_path_mst`

**Dijkstra Shortest-Path Routing** and **Kruskal Minimum Spanning Tree (MST)** library and CLI in Rust (`edition = "2024"`) built on `petgraph` and `plotters` to trace high-affinity attack/traffic paths and extract core backbone topologies in enterprise network traffic graphs.

## Overview

`gds_path_mst` ingests network flow CSV records (`Src_Node`, `Dst_Node`, `Fwd_Bytes`, `Bwd_Bytes`, `Label`), aggregates directed traffic into a `petgraph::DiGraph<NetworkNode, FlowEdge>`, maps positive flow metrics to inverse traversal costs ($\text{cost} = 1 / w$), and provides two complementary graph algorithms:

* **Dijkstra Shortest Path (`compute_shortest_path`):** Finds the minimum-cost route between a source and target node across directed or undirected edges. On the 510-node enterprise dataset, both `FlowCount` (`undirected: true`) and `AttackCount` (`undirected: false`) identify a direct 1-hop path `Ext_Attacker -> DB_Server` with `TotalCost = 0.007519` ($1 / 133$, `133` flows, `133` attacks).
* **Kruskal Minimum Spanning Tree (`compute_minimum_spanning_tree`):** Extracts a minimum-cost spanning forest/tree using path-compressed Union-Find. Under `FlowCount` weighting, it selects `509` edges spanning all `510` nodes (`TotalCost = 7.310681`), highlighting high-volume core infrastructure links (`Public_Web_Server - SIEM_Log` with `1,623` flows, `WAF - AD_Server` with `1,613` flows, `VPN_ZTNA - File_Server` with `1,603` flows) alongside high-frequency attack links (`Ext_Attacker - SIEM_Log` with `148` attack flows).

## Key Features

* **Inverse-Weight Cost Mapping (`PathWeightBy`):**
  * `Uniform`: Constant hop cost of $1.0$.
  * `FlowCount`: $\text{cost} = 1 / \text{flow\_count}$ for edges with $\text{flow\_count} > 0$.
  * `TotalBytes`: $\text{cost} = 1 / \text{total\_bytes}$ for edges with $\text{total\_bytes} > 0$.
  * `AttackCount`: $\text{cost} = 1 / \text{attack\_count}$ for edges with $\text{attack\_count} > 0$.
* **Directed & Undirected Shortest-Path Search:** Configurable traversal direction (`undirected: bool`) with detailed hop-by-hop metrics (`from`, `to`, `cost`, `flows`, `attacks`).
* **Deterministic Kruskal MST:** Sorts candidate edges by `(cost, u, v)` and merges components via disjoint-set Union-Find with union-by-rank.
* **Text Reports & PNG Visualizations:** Exports formatted console/file reports (`render_shortest_path_report`, `render_mst_report`, `write_report_file`) and `plotters` PNG bar charts (`write_mst_chart`) with zero-cost safeguard handling.

## Project Structure

```text
gds_path_mst/
├── Cargo.toml                  # Package manifest and dependencies
├── README.md                   # Module documentation
├── src/
│   ├── lib.rs                  # CSV loader, Dijkstra shortest path, Kruskal MST, report & PNG chart exporters
│   └── main.rs                 # CLI runner for Ext_Attacker -> DB_Server routing and FlowCount MST
└── tests/
    └── path_mst_tests.rs       # Integration tests for shortest path, MST edge count, and missing-node errors
```

### Dependencies

* `anyhow` (`1.0`) — Contextual error propagation in `src/main.rs`
* `thiserror` (`2.0`) — Typed `PathMstError` variants (`CsvRead`, `FileWrite`, `NodeNotFound`)
* `csv` (`1.3`) & `serde` (`1.0`) — CSV parsing for `Src_Node`, `Dst_Node`, `Fwd_Bytes`, `Bwd_Bytes`, and `Label`
* `petgraph` (`0.8`) & `rustworkx-core` (`0.18`) — Directed graph representation and GDS ecosystem support
* `plotters` (`0.3`) — PNG bar chart rendering for lowest-cost MST edges
* `tempfile` (`3.10`, dev) — Temporary file test support

## Getting Started

### Prerequisites

* Rust toolchain supporting `edition = "2024"` and `cargo`
* Dataset available at `./data/enterprise_network_traffic_dirty_test.csv` (or adjust `csv_path` in `src/main.rs`)

### Run Tests

```bash
cargo test
```

### Run the CLI

```bash
cargo run
```

`src/main.rs` loads the enterprise traffic graph and runs:
1. **Shortest Path (`Ext_Attacker -> DB_Server`, `FlowCount`, `undirected: true`):** Reports the 1-hop path (`cost = 0.007519`, `133` flows).
2. **Shortest Path (`Ext_Attacker -> DB_Server`, `AttackCount`, `undirected: false`):** Reports the directed 1-hop attack path (`cost = 0.007519`, `133` attacks).
3. **Kruskal MST (`FlowCount`):** Computes all `509` spanning edges (`Total Cost = 7.310681`) and renders the top 10 lowest-cost backbone links.

### Generated Artifacts

* `shortest_paths.txt` — Detailed hop-by-hop reports for both shortest-path queries
* `mst_flow.txt` — Top 25 lowest-cost edges from the `FlowCount` Minimum Spanning Tree
* `mst_flow_top10.png` — Bar chart visualizing the top 10 lowest-cost MST edges

## Library API Usage

```rust
use gds_path_mst::{
    PathWeightBy, ShortestPathConfig, build_traffic_graph, compute_minimum_spanning_tree,
    compute_shortest_path, load_traffic_rows, render_mst_report, render_shortest_path_report,
};

fn run_path_and_mst() -> anyhow::Result<()> {
    let rows = load_traffic_rows("./data/enterprise_network_traffic_dirty_test.csv")?;
    let graph = build_traffic_graph(&rows);

    let path_report = compute_shortest_path(
        &graph,
        &ShortestPathConfig {
            source: "Ext_Attacker".into(),
            target: "DB_Server".into(),
            weight_by: PathWeightBy::AttackCount,
            undirected: false,
        },
    )?;
    println!("{}", render_shortest_path_report(&path_report));

    let mst_report = compute_minimum_spanning_tree(&graph, PathWeightBy::FlowCount)?;
    println!("{}", render_mst_report(&mst_report, 10));

    Ok(())
}
```

## Author

Radim Közl