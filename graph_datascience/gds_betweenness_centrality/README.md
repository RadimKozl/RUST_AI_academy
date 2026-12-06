# `gds_betweenness_centrality`

Brandes betweenness centrality analysis for enterprise network traffic graphs in Rust (Edition 2024), built on top of `petgraph` with automated text reporting and `plotters` PNG visualizations.

## Overview

Betweenness centrality identifies **broker, transit, and chokepoint nodes** that lie on shortest paths across a network. In enterprise security and traffic analytics, high-betweenness nodes represent critical gateways, backbone transits, or central infrastructure servers where disruption or compromise can affect broad connectivity.

Key capabilities:
- **Brandes' Algorithm**: Exact shortest-path dependency accumulation for unweighted (`Uniform`, BFS) and positive-cost weighted (`FlowCount`, `TotalBytes`, `AttackCount`, Dijkstra) graphs.
- **Directed & Undirected Modes**: Supports directed graphs (`undirected: false`) and undirected shortest-path traversal (`undirected: true`) with proper pairwise normalization.
- **Edge Cost Mapping**: Maps positive edge weights $w > 0$ to traversal cost $\text{cost} = 1 / w$, so higher traffic or attack counts act as lower-cost (preferred) paths.
- **Zero-Score Chart Safeguard**: Handles zero-betweenness graphs (such as direct single-hop attack edges where no paths of length $\ge 2$ exist) cleanly without degenerate axis ticks, rendering an informative status label.
- **Automated Outputs**: Generates formatted console/text reports and PNG bar charts via `plotters`.

## Project Structure

```text
gds_betweenness_centrality/
├── Cargo.toml
├── README.md
├── src/
│   ├── lib.rs
│   └── main.rs
└── tests/
    └── betweenness_tests.rs
```

## Configuration (BetweennessConfig)

- `weight_by`: `Uniform` (hop count, cost `1.0`), `FlowCount` (`1.0 / flow_count`), `TotalBytes` (`1.0 / total_bytes`), or `AttackCount` (`1.0 / attack_count`).

- `normalize`: Normalizes scores to `[0.0, 1.0]` using `1 / ((N - 1)(N - 2))` for directed graphs (and half that denominator for undirected graphs when `N > 2`).

- `undirected`: When `true`, treats graph edges bidirectionally during shortest-path computation and halves accumulated scores to account for unordered pairs.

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

- `betweenness_topo.txt` & `betweenness_topo_top10.png` (`Uniform`, `undirected`: `true`, `normalize`: `true`)
- `betweenness_attack.txt` & `betweenness_attack_top10.png` (`AttackCount`, `undirected`: `false`, `normalize`: `true`)