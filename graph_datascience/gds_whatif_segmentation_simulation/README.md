# Graph Data Science (GDS) & What-If Network Segmentation Simulation in Rust

A pure Rust Graph Data Science (GDS) library and CLI application (`gds_whatif_segmentation_simulation`) built on `petgraph` for analyzing enterprise network traffic, computing structural graph metrics, simulating security segmentation policies ("What-If" analysis), and exporting DOT, SVG, and PNG reports.

---

## Features

* **CSV Traffic Ingestion (`load_traffic_rows`, `build_traffic_graph`)**: Parses traffic flow records (`Src_Node`, `Dst_Node`, `Src_IP`, `Dst_IP`, ports, protocol, `Fwd_Bytes`, `Bwd_Bytes`, `Label`), tolerating missing byte values and aggregating multi-flow edges into a directed `DiGraph<NetworkNode, FlowEdge>`.
* **Deterministic Graph Construction**: Uses ordered collections (`BTreeSet` / `BTreeMap`) during node and edge aggregation so node creation and edge indexing remain deterministic across runs.
* **Bounded Subgraph Extraction (`extract_subgraph`)**: Extracts top subgraphs constrained by `max_nodes`, `max_edges`, `only_attacks`, and ranking criterion (`FlowCount` or `AttackCount`), with budget validation (`TrafficGraphError::InvalidSubgraphBudget`).
* **Graph Analytics (`analyze_traffic_graph`)**:
  * Directed cycle detection (`is_cyclic_directed`), weakly connected components (`connected_components`), and strongly connected components (`kosaraju_scc`).
  * Exact normalized Brandes betweenness centrality (`compute_exact_brandes_betweenness`, `endpoints = false`).
  * In/out degree, flow counts, attack counts, and byte volumes per node.
  * BFS reachability & hop distances (`hop_distances`) and weighted Dijkstra shortest paths (`cost = 1.0 / attack_count` for attack edges, or `1000.0 + 1.0 / flow_count` otherwise) from a source node such as `Ext_Attacker`.
* **What-If Segmentation Simulation (`simulate_segmentation`)**: Clones the graph, removes matching `(src_node -> dst_node)` edges safely in reverse index order to avoid `petgraph` edge-index shifting issues, re-runs GDS analysis, and compares baseline vs. segmented reachability and attack counts without mutating the original graph.
* **Reporting & Visualization**:
  * Terminal summaries (`render_graph_summary`, `render_analysis_report`, `render_segmentation_report`).
  * Graphviz DOT export (`render_traffic_dot`, `write_dot_file`).
  * Pure-Rust circular layout SVG subgraphs (`write_subgraph_svg`) and SVG dashboards (`write_analysis_report_svg`, `write_segmentation_report_svg`).
  * Attack bar chart by destination node via `plotters` (`write_attacks_by_dst_chart`).

---

## Project Structure

```text
.
├── Cargo.toml
├── src/
│   ├── lib.rs              # Core GDS algorithms, segmentation simulation, DOT/SVG/PNG exporters
│   └── main.rs             # CLI workflow reading CSV traffic data and exporting reports
└── tests/
    └── subgraph_tests.rs   # Integration tests for budgets, centrality, rendering, and segmentation
```

## Key Implementation Details & Gotchas

1. **Safe Multi-Edge Removal in** `petgraph`: `DiGraph::remove_edge` swaps the last edge into the removed slot, shifting indices. Collecting target `EdgeIndex` values first and iterating `.rev()` preserves validity for remaining indices during removal.
2. **Deterministic Edge Indexing:** Aggregating edges with `BTreeMap<(NodeIndex, NodeIndex), EdgeAcc>` instead of a `HashMap` prevents non-deterministic edge ordering between runs.
3. **DOT Attribute Quoting:** In `render_traffic_dot`, raw string literals formatting node attributes (`label` and `shape`) must properly close quotes around both values (`r#"label="{}" shape="{}""#`).

## Running Tests and the CLI

Run the full test suite:

```shell
cargo test
```

Run integration tests repeatedly to verify determinism:

```shell
1..20 | ForEach-Object { cargo test --quiet --test subgraph_tests }
```

Run the application against the dataset configured in `src/main.rs` (`data/enterprise_network_traffic_dirty_test.csv`):

```shell
cargo run
```

This generates:

- `subgraph_top_traffic.dot` and `subgraph_top_traffic.svg`
- `subgraph_attacks.dot` and `subgraph_attacks.svg`
- `attacks_by_dst.png`
- `analysis_report.svg`
- `segmentation_report.svg`