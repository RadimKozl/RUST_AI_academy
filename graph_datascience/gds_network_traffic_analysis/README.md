# Enterprise Network Traffic Graph Analysis (`gds_network_traffic_analysis`)

A Rust **Graph Data Science (GDS)** pipeline and visualization toolkit for loading dirty enterprise network traffic logs, constructing a directed flow graph with `petgraph`, computing structural and centrality metrics (including an exact Brandes betweenness centrality implementation and weighted shortest paths), and exporting Graphviz DOT, SVG, and `plotters` PNG artifacts.

---

## Key Features

- **Resilient CSV Ingestion (`load_traffic_rows` & `build_traffic_graph`):**
  - Parses enterprise network traffic records (`Timestamp`, `Src_Node`, `Dst_Node`, `Src_IP`, `Dst_IP`, `Src_Port`, `Dst_Port`, `Protocol`, `Fwd_Bytes`, `Bwd_Bytes`, `Label`).
  - Tolerates dirty/missing numeric byte fields (`Option<f64>`) while tracking ingestion diagnostics (`total_rows`, `attack_rows`, `missing_fwd_bytes`, `missing_bwd_bytes`).
  - Aggregates parallel records between `(Src_Node, Dst_Node)` into directed `FlowEdge` weights (`flow_count`, `attack_count`, `total_bytes`, sorted unique `protocols`).
- **Bounded Subgraph Extraction (`extract_subgraph`):**
  - Extracts focused subgraphs under `SubgraphConfig` budgets (`max_nodes`, `max_edges`, `only_attacks`, and `EdgeRankBy::{FlowCount, AttackCount}`).
  - Validates budget constraints via `TrafficGraphError::InvalidSubgraphBudget`.
- **Graph Data Science Analytics (`analyze_traffic_graph` & `compute_exact_brandes_betweenness`):**
  - **Topology & Connectivity:** Directed cycle detection (`is_cyclic_directed`), weakly connected components (`connected_components`), and strongly connected components (`kosaraju_scc`).
  - **Centrality:** In/out/total degree, flow/attack/byte volume hubs, and a pure-Rust **exact Brandes betweenness centrality** (`endpoints = false`, normalized by $(N - 1)(N - 2)$ for $N > 2$).
  - **Attacker Reachability & Paths:** BFS hop reachability (`Bfs`) and Dijkstra shortest paths (`dijkstra`) weighted by inverse attack intensity ($\text{cost} = 1 / \text{attack\_count}$ for attack edges, or $1000 + 1 / \max(\text{flow\_count}, 1)$ for non-attack edges).
- **Multi-Format Exports:**
  - **Graphviz DOT:** `write_dot_file` / `render_traffic_dot` (`subgraph_top_traffic.dot`, `subgraph_attacks.dot`).
  - **Pure-Rust SVG:** `write_subgraph_svg` and 4-panel dashboard `write_analysis_report_svg` (`analysis_report.svg`).
  - **Charts (`plotters`):** `write_attacks_by_dst_chart` (`attacks_by_dst.png`).

---

## Project Structure

```text
gds_network_traffic_analysis/
├── Cargo.toml
├── README.md
├── data/
│   └── enterprise_network_traffic_dirty_test.csv
├── src/
│   ├── lib.rs
│   └── main.rs
└── tests/
    └── subgraph_tests.rs
```

---

## Prerequisites & Setup

1. Install the **Rust** toolchain (`rustc`, `cargo`) with **Edition 2024** support.
2. Place your dataset at `data/enterprise_network_traffic_dirty_test.csv` (or update `csv_path` in `src/main.rs`).

### Dependencies (`Cargo.toml`)

- `anyhow` — contextual error propagation in the binary
- `csv` & `serde` — CSV deserialization into `TrafficRow`
- `thiserror` — structured domain error type `TrafficGraphError`
- `petgraph` — directed graph (`DiGraph`), connectivity, cycle checks, BFS, Dijkstra, and DOT formatting
- `plotters` — PNG bar chart rendering (`attacks_by_dst.png`)
- `tempfile` (`[dev-dependencies]`) — temporary directories in integration tests

---

## Running Tests and the Pipeline

Run the integration test suite:

```bash
cargo test
```

Run the end-to-end analysis and export pipeline:

```bash
cargo run
```

### Generated Artifacts

When executed against the full dataset, `cargo run` prints summaries and the GDS report to stdout and writes:

- `subgraph_top_traffic.dot` & `subgraph_top_traffic.svg` — top traffic subgraph (up to 10 nodes, 12 edges, ranked by `FlowCount`)
- `subgraph_attacks.dot` & `subgraph_attacks.svg` — attack-focused subgraph (up to 8 nodes, 10 edges, ranked by `AttackCount`)
- `attacks_by_dst.png` — attack flow counts per destination node
- `analysis_report.svg` — 4-panel SVG summary of attack targets, exact Brandes bridge nodes, top flow hubs, and attacker reachability/Dijkstra costs

---

## Interpreting the Findings (Sample Dataset)

On a sample run of `112,613` rows (`794` attacks) forming a `510`-node, `2,219`-edge directed graph:

- **DAG Structure:** `Cyclic: false`, `WCC: 1`, and `SCC: 510` (`largest SCC: 1`), indicating a strictly forward-flowing directed acyclic network without feedback loops.
- **Direct 1-Hop Exposure:** `Ext_Attacker` reaches `7` nodes at `min_hops: 1` (`SIEM_Log`, `File_Server`, `DB_Server`, `AD_Server`, `WAF`, `VPN_ZTNA`, `Public_Web_Server`), meaning internal servers receive direct attack edges rather than only multi-hop perimeter traffic.
- **Exact Betweenness (`endpoints = false`):** When all shortest paths between `Ext_Attacker` and target servers are single-hop, intermediate betweenness centrality is `0.000000`, whereas multi-hop relay topologies (such as traffic forced through perimeter nodes to reach internal hosts) yield positive bridge scores.