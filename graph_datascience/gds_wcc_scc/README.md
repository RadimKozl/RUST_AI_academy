# `gds_wcc_scc`

Weakly and Strongly Connected Components (WCC / SCC) analysis for enterprise network traffic graphs in Rust (Edition 2024), built on top of `petgraph` with automated text reporting and `plotters` PNG visualizations.

## Overview

Connected component analysis reveals structural reachability, network segmentation, and communication cycles across enterprise traffic graphs:
- **Weakly Connected Components (WCC)**: Groups nodes that are connected when ignoring edge direction, helping identify isolated subnets, disconnected hosts, or whether the network forms a single unified topology.
- **Strongly Connected Components (SCC — Tarjan's Algorithm)**: Groups nodes that are mutually reachable along directed paths, exposing bidirectional communication loops, cyclic lateral movement/feedback paths, and single-node (`size = 1`, non-cyclic) sources/sinks without a directed return path.

Key capabilities:
- **Graph Construction**: Aggregates directed `TrafficRow` records (`Src_Node`, `Dst_Node`, `Fwd_Bytes`, `Bwd_Bytes`, `Label`) into a `petgraph::DiGraph<NetworkNode, FlowEdge>` tracking `flow_count`, `attack_count`, and `total_bytes`.
- **WCC & SCC Diagnostics**: Computes component counts, largest component size, singleton counts, cyclic component counts, internal flows/attacks, and representative member lists.
- **Automated Outputs**: Renders formatted reports (`wcc_report.txt`, `scc_report.txt`) and bar charts (`wcc_top10.png`, `scc_top10.png`) via `plotters`.

## Project Structure

```text
gds_wcc_scc/
├── Cargo.toml
├── README.md
├── src/
│   ├── lib.rs
│   └── main.rs
└── tests/
    └── wcc_scc_tests.rs
```

## Key Types & Functions

- ComponentMode: `Wcc` or `Scc`.
- `compute_wcc(&graph)`: Breadth-first traversal over the underlying undirected adjacency structure.
- `compute_scc(&graph)`: Strongly connected components via `petgraph::algo::tarjan_scc`.
- `render_component_report(&report, top_n)` & `write_component_report_file(...)`: Generates human-readable component summaries.
- `write_component_chart(&report, top_n, output_png)`: Renders top component sizes as a PNG chart.
  
## Running Tests & Analysis
Run unit/integration tests:

```bash
cargo test
```

Run the sample traffic analysis pipeline:

```bash
cargo run
```

By default, `src/main.rs` loads `./data/enterprise_network_traffic_dirty_test.csv` and produces:

- `wcc_report.txt` & `wcc_top10.png`
- `scc_report.txt` & `scc_top10.png`