# Enterprise Network Traffic Graph (`gds_enterprise_traffic_graph`)

A pure Rust Graph Data Science (GDS) pipeline for ingesting noisy ("dirty") enterprise cybersecurity network traffic logs, projecting flow records into a weighted directed graph, extracting bounded subgraphs, and rendering visual outputs (Graphviz DOT, standalone SVG diagrams, and PNG analytics charts).

## Overview

Network flow telemetry in real-world or simulated security environments frequently contains missing numeric metrics (`NaN` / empty fields in byte counts, durations, or TCP flags) alongside high-volume normal traffic and sparse attack events.

This project parses the **Cybersecurity Architecture Traffic Simulation** dataset (`enterprise_network_traffic_dirty_test.csv`, 112,613 flow records across 510 unique nodes and 2,219 directed node pairs) without panicking on incomplete rows, aggregates flows into a directed graph (`petgraph::graph::DiGraph`), and generates focused, human-readable subgraphs and visualizations.

### Key Capabilities

- **Resilient CSV Ingestion (`load_traffic_rows`):** Uses `csv` and `serde` with `Option<f64>` / `Option<u32>` fields to handle missing `Fwd_Bytes`, `Bwd_Bytes`, and port values cleanly while tracking data-quality statistics.
- **Directed Traffic Graph Projection (`build_traffic_graph`):** Aggregates raw flow records into a `DiGraph<NetworkNode, FlowEdge>` storing total flow counts, attack counts, cumulative transferred bytes, and observed protocols (`TCP`, `UDP`, `ICMP`) per directed edge.
- **Bounded Subgraph Extraction (`extract_subgraph`):** Extracts deterministic subgraphs constrained by `max_nodes` and `max_edges`, ranked by total flow volume (`EdgeRankBy::FlowCount`) or security incidents (`EdgeRankBy::AttackCount`), with optional attack-only filtering (`only_attacks`).
- **Pure Rust & Graphviz Visualization:**
  - **Graphviz DOT (`write_dot_file`):** Exports styled `.dot` files highlighting attack edges in red.
  - **Standalone SVG (`write_subgraph_svg`):** Computes circular 2D node layouts and writes vector `.svg` diagrams directly in pure Rust with no external CLI dependencies.
  - **PNG Analytics Chart (`write_attacks_by_dst_chart`):** Generates a bar chart of attack traffic per destination node using `plotters`.

---

## Project Structure

```text
gds_enterprise_traffic_graph/
├── data/
│   └── enterprise_network_traffic_dirty_test.csv
├── src/
│   ├── lib.rs          # Core data models, CSV loader, graph builder, subgraph extractor & renderers
│   └── main.rs         # CLI entry point generating summaries, DOT, SVG, and PNG artifacts
├── tests/
│   └── subgraph_tests.rs # Integration tests for subgraph budgets and SVG/PNG output generation
├── Cargo.toml
└── README.md
```

---

## Getting Started

### Prerequisites

- **Rust Toolchain:** Rust `1.85+` (configured with Rust `edition = "2024"` in `Cargo.toml`).
- **Optional:** [Graphviz](https://graphviz.org/) (`dot` CLI) if you wish to manually render the exported `.dot` files in addition to the built-in pure Rust `.svg` and `.png` outputs.

### Dataset Setup

Place `enterprise_network_traffic_dirty_test.csv` inside the `data/` directory:

```text
data/enterprise_network_traffic_dirty_test.csv
```

### Build, Test, and Run

Run the test suite:

```bash
cargo test
```

Run the pipeline on the dataset:

```bash
cargo run --release
```

---

## Generated Outputs

Running `cargo run` prints a terminal summary of the full graph and extracted subgraphs, and writes the following artifacts to the project root:

| File | Format | Description |
| :--- | :--- | :--- |
| `subgraph_top_traffic.dot` | Graphviz DOT | Top traffic subgraph (`max_nodes = 10`, `max_edges = 12`) ranked by flow count |
| `subgraph_top_traffic.svg` | Vector SVG | Pure Rust circular-layout rendering of the top traffic subgraph |
| `subgraph_attacks.dot` | Graphviz DOT | Attack-only subgraph (`max_nodes = 8`, `max_edges = 10`) ranked by attack count |
| `subgraph_attacks.svg` | Vector SVG | Pure Rust rendering highlighting attack paths (e.g., `Ext_Attacker` to internal servers) |
| `attacks_by_dst.png` | Raster PNG | Bar chart of total `Attack` flows per destination node (`Dst_Node`) rendered via `plotters` |

To convert any `.dot` file with Graphviz CLI:

```bash
dot -Tsvg subgraph_attacks.dot -o subgraph_attacks_graphviz.svg
dot -Tpng subgraph_top_traffic.dot -o subgraph_top_traffic_graphviz.png
```

---

## Sample Output Summary

When executed against `enterprise_network_traffic_dirty_test.csv`:

- **Full Graph:** `510` nodes, `2,219` directed edges aggregated from `112,613` rows (`794` attack flows, `12,575` missing `Fwd_Bytes`, `33,014` missing `Bwd_Bytes`).
- **Top Traffic Subgraph:** Highlights high-volume normal `TCP` communication between edge/security gateways (`Public_Web_Server`, `WAF`, `VPN_ZTNA`) and core infrastructure (`SIEM_Log`, `AD_Server`, `File_Server`, `DB_Server`).
- **Attack Subgraph:** Isolates malicious `TCP` and `ICMP` traffic originating from `Ext_Attacker` targeting `SIEM_Log`, `File_Server`, `DB_Server`, `AD_Server`, `WAF`, `VPN_ZTNA`, and `Public_Web_Server`.

---

## Dependencies

- [`petgraph`](https://crates.io/crates/petgraph) (`0.8`) — Directed graph data structures and DOT export.
- [`rustworkx-core`](https://crates.io/crates/rustworkx-core) (`0.18`) — Graph algorithms backend compatible with `petgraph`.
- [`plotters`](https://crates.io/crates/plotters) (`0.3`) — Pure Rust 2D data plotting and PNG chart rendering.
- [`csv`](https://crates.io/crates/csv) (`1.3`) & [`serde`](https://crates.io/crates/serde) (`1.0`) — Fast, fault-tolerant CSV deserialization.
- [`thiserror`](https://crates.io/crates/thiserror) (`2.0`) & [`anyhow`](https://crates.io/crates/anyhow) (`1.0`) — Typed library errors and application error context.