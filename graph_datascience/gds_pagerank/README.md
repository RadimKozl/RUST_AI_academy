# `gds_pagerank`

Graph Data Science (GDS) **PageRank** and **Personalized PageRank (PPR)** library and CLI in Rust (`edition = "2024"`) for analyzing enterprise network traffic graphs built from flow CSV logs.

## Overview

`gds_pagerank` ingests network traffic flow records (`Src_Node`, `Dst_Node`, `Fwd_Bytes`, `Bwd_Bytes`, `Label`), aggregates directed node-to-node communications into a `petgraph::DiGraph<NetworkNode, FlowEdge>`, and runs power-iteration **Global PageRank** as well as **Personalized PageRank (PPR)**.

By supporting multiple edge-weighting modes (`Uniform`, `FlowCount`, `TotalBytes`, `AttackCount`) and custom personalization seed vectors, the tool distinguishes between high-volume infrastructure hubs (such as ISPs and core internal servers) and lateral-movement / attack blast-radius targets reachable from specific threat actors (such as `Ext_Attacker`).

## Key Features

* **CSV Ingestion & Directed Graph Aggregation:** Parses flow logs via `csv` and `serde`, trims node identifiers, collapses duplicate `(Src_Node, Dst_Node)` pairs into `FlowEdge` (`flow_count`, `attack_count`, `total_bytes`), and classifies any `Label != "Normal"` as an attack.
* **Weighted Global PageRank & Personalized PageRank (PPR):**
  * **Global PageRank (`personalization_seeds: vec![]`):** Uniform teleportation probability $p_i = \frac{1}{N}$ across all $N$ nodes.
  * **Personalized PageRank (`personalization_seeds: vec![...]`):** Concentrates teleportation mass $p_i = \frac{1}{|S|}$ exclusively on unique seed nodes $S$, quantifying attack propagation and target exposure from specific sources.
* **Dangling Node Mass Conservation:** Nodes with zero outgoing weighted edges (sinks such as `ISP_A`, `ISP_B`, `DB_Server`, or `SIEM_Log`) redistribute their probability mass according to the teleportation vector $p$, preserving $\sum_{i=1}^{N} r_i = 1.0$ at every iteration.
* **$L_1$ Convergence Tracking:** Monitors $\|r^{(t)} - r^{(t-1)}\|_1 \le \text{tolerance}$ and reports exact iteration counts, convergence status, and final $L_1$ delta.
* **Text Reports & PNG Bar Charts:** Generates formatted tabular reports (`render_pagerank_report`, `write_pagerank_report_file`) and `plotters`-rendered PNG bar charts (`write_pagerank_chart`) color-coded in blue for Global PageRank and red for Personalized PageRank.

## Mathematical Formulation

At each iteration $t$, the rank vector $r^{(t)}$ is updated via weighted power iteration:

$$
r^{(t)}_v = d \sum_{u \in \mathcal{N}^{-}(v)} r^{(t-1)}_u \frac{w(u, v)}{\sum_{k \in \mathcal{N}^{+}(u)} w(u, k)} + \left(d \sum_{u \in \mathcal{D}} r^{(t-1)}_u + (1 - d)\right) p_v
$$

where:
* $d \in (0, 1)$ is the damping factor (default `0.85`),
* $w(u, v)$ is the selected edge weight (`Uniform`, `FlowCount`, `TotalBytes`, or `AttackCount`),
* $\mathcal{D}$ is the set of dangling nodes with zero outgoing positive edge weight,
* $p$ is the normalized teleportation / personalization distribution ($\sum_v p_v = 1$).

## Project Structure

```text
gds_pagerank/
├── Cargo.toml                  # Package manifest and dependencies
├── src/
│   ├── lib.rs                  # CSV loader, graph builder, PageRank/PPR engine, report & PNG exporters
│   └── main.rs                 # CLI runner comparing Global PageRank vs. Ext_Attacker PPR
└── tests/
    └── pagerank_tests.rs       # Unit/integration tests for mass conservation, PPR focus, and seed validation
```

### Dependencies

* `anyhow` (`1.0`) — Application-level error context in `src/main.rs`
* `thiserror` (`2.0`) — Typed `PageRankError` definitions in `src/lib.rs`
* `csv` (`1.3`) & `serde` (`1.0`) — Flexible header-based CSV deserialization
* `petgraph` (`0.8`) — Directed graph representation (`DiGraph`) and incident edge traversal
* `plotters` (`0.3`) — PNG bar chart rendering
* `rustworkx-core` (`0.18`) & `tempfile` (`3.10`, dev) — Ecosystem compatibility and test utilities

## Getting Started

### Prerequisites

* Rust toolchain supporting `edition = "2024"` and `cargo`
* Input CSV dataset located at `../gds_community_detection/data/enterprise_network_traffic_dirty_test.csv` (or update `csv_path` in `src/main.rs`)

### Run Tests

```bash
cargo test
```

The test suite verifies:
1. Probability mass conservation ($\sum \text{score} = 1.0$) in the presence of dangling sink nodes.
2. Concentration of Personalized PageRank scores on the seed node (`Ext_Attacker`) and its reachable attack targets (`SIEM_Log`).
3. Rejection of unknown personalization seed names with `PageRankError::UnknownSeedNode`.

### Run the CLI

```bash
cargo run
```

By default, `src/main.rs` runs both models with `damping: 0.85`, `max_iterations: 300`, and `tolerance: 1e-9`:
1. **Global PageRank** weighted by `PageRankWeightBy::FlowCount` (converges in ~123 iterations).
2. **Personalized PageRank** seeded on `["Ext_Attacker"]` weighted by `PageRankWeightBy::AttackCount` (converges in ~132 iterations).

### Generated Artifacts

Running `cargo run` prints the Top 12 rankings to `stdout` and writes four output files in the working directory:

* `pagerank_global.txt` — Top 25 nodes ranked by Global PageRank (`FlowCount`)
* `pagerank_attacker_ppr.txt` — Top 25 nodes ranked by Personalized PageRank (`seeds: Ext_Attacker`, `AttackCount`)
* `pagerank_global_top10.png` — Bar chart of the Top 10 Global PageRank nodes
* `pagerank_attacker_ppr_top10.png` — Bar chart of the Top 10 Personalized PageRank nodes

## Library API Usage

```rust
use gds_pagerank::{
    PageRankConfig, PageRankWeightBy, build_traffic_graph, compute_pagerank, load_traffic_rows,
    render_pagerank_report,
};

fn analyze() -> anyhow::Result<()> {
    let rows = load_traffic_rows("data/enterprise_network_traffic_dirty_test.csv")?;
    let graph = build_traffic_graph(&rows);

    let config = PageRankConfig {
        damping: 0.85,
        max_iterations: 300,
        tolerance: 1e-9,
        weight_by: PageRankWeightBy::AttackCount,
        personalization_seeds: vec!["Ext_Attacker".to_string()],
    };

    let report = compute_pagerank(&graph, &config)?;
    assert!(report.converged);
    println!("{}", render_pagerank_report(&report, 10));
    Ok(())
}
```

## Error Handling

`compute_pagerank` and file helpers return `Result<_, PageRankError>` for:
* `PageRankError::CsvRead` — Missing file or malformed CSV record
* `PageRankError::FileWrite` — Failure writing `.txt` or `.png` artifacts
* `PageRankError::InvalidConfig` — `damping` outside `(0.0, 1.0)`, `max_iterations == 0`, or `tolerance <= 0.0`
* `PageRankError::UnknownSeedNode` — Any node in `personalization_seeds` not present in the graph

## Author

Radim Közl