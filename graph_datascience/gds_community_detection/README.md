# `gds_community_detection`

Graph Data Science (GDS) community detection library and CLI in Rust (`edition = "2024"`) for analyzing enterprise network traffic graphs built from flow CSV logs.

## Overview

`gds_community_detection` loads network flow records (`Src_Node`, `Dst_Node`, `Fwd_Bytes`, `Bwd_Bytes`, `Label`), constructs a directed aggregated `petgraph::DiGraph<NetworkNode, FlowEdge>`, and runs deterministic **Label Propagation (LPA)** weighted by either `FlowCount` or `AttackCount`. It also computes directed modularity ($Q$), tracks internal vs. crossing flow/attack counts per community, and exports text reports, SVG dashboards, PNG charts, and community-colored Graphviz DOT graphs.

## Features

* **CSV Ingestion & Graph Construction:** Parses flow rows with `csv` and `serde`, trims node names, aggregates duplicate `(Src_Node, Dst_Node)` pairs into `FlowEdge` (`flow_count`, `attack_count`, `total_bytes`), and counts non-`"Normal"` labels as attacks.
* **Deterministic Label Propagation (LPA):** Orders nodes deterministically by name, propagates labels across outgoing edges (and optionally incoming edges when `treat_undirected_for_propagation = true`), breaks ties deterministically, and compacts community IDs by descending community size.
* **Directed Modularity ($Q$):** Evaluates community partition quality over directed edge weights using in-degree and out-degree strengths.
* **Multiple Export Formats:**
  * Plain-text summary reports (`render_community_report`, `write_community_report_file`)
  * SVG summary dashboard (`write_community_report_svg`)
  * PNG bar chart of top communities by member count via `plotters` (`write_community_sizes_chart`)
  * Community-colored Graphviz DOT output highlighting attack edges in red (`render_community_dot`, `write_community_dot_file`)

## Project Structure

* `Cargo.toml` — Package manifest and dependencies (`anyhow`, `csv`, `serde`, `thiserror`, `petgraph`, `rustworkx-core`, `plotters`, and `tempfile` for dev/tests).
* `src/lib.rs` — Core data types, CSV loader, graph builder, LPA implementation, modularity calculation, and text/SVG/PNG/DOT exporters.
* `src/main.rs` — CLI entry point reading `data/enterprise_network_traffic_dirty_test.csv` and generating flow/attack reports and visualizations.
* `tests/` — Unit and integration tests covering deterministic LPA runs and configuration validation.

## Getting Started

### Prerequisites

* Rust toolchain supporting `edition = "2024"` and `cargo`.
* Input dataset at `data/enterprise_network_traffic_dirty_test.csv` when running the default binary.

### Build and Test

```bash
cargo test
```

### Run the Binary

```bash
cargo run
```

By default, `src/main.rs` runs LPA with `max_iterations: 30` and `treat_undirected_for_propagation: true` for both `CommunityWeightBy::FlowCount` and `CommunityWeightBy::AttackCount`, printing reports to stdout and writing:

- communities_by_flow.txt
- communities_by_attack.txt
- communities_by_flow.svg
- communities_by_attack.svg
- communities_by_attack_top10.png
- communities_by_attack.dot

## Configuration & API Highlights

```rust
use gds_community_detection::{
    CommunityWeightBy, LabelPropagationConfig, build_traffic_graph, detect_communities_lpa,
    load_traffic_rows,
};

let rows = load_traffic_rows("data/enterprise_network_traffic_dirty_test.csv")?;
let graph = build_traffic_graph(&rows);

let report = detect_communities_lpa(
    &graph,
    LabelPropagationConfig {
        max_iterations: 30,
        weight_by: CommunityWeightBy::AttackCount,
        treat_undirected_for_propagation: true,
    },
)?;
```

* `LabelPropagationConfig::default()` sets `max_iterations: 25`, `weight_by: CommunityWeightBy::FlowCount`, and `treat_undirected_for_propagation: true`.
* Passing `max_iterations: 0` returns `Err(CommunityError::InvalidConfig)`.

## Author

Radim Közl
