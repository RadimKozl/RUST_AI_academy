# `gds_triangles`

**Triangle Counting** and **Local / Global Clustering Coefficient** analysis library and CLI in Rust (`edition = "2024"`) built on `petgraph` and `plotters` to measure local neighborhood density, detect lateral movement clusters, and identify structural anomalies in enterprise network traffic graphs.

## Overview

`gds_triangles` parses network traffic CSV logs (`Src_Node`, `Dst_Node`, `Fwd_Bytes`, `Bwd_Bytes`, `Label`), constructs a directed `petgraph::DiGraph<NetworkNode, FlowEdge>`, projects qualifying links into an undirected simple graph, and computes triangle-based closure metrics:

* **Triangle Count ($T(u)$):** The number of closed 3-node cliques $\{u, v, w\}$ incident to node $u$, computed via sorted forward neighbor intersection ($u < v < w$).
* **Local Clustering Coefficient ($C(u)$):** The ratio of closed triangles around node $u$ to the maximum possible neighbor pairs:
  $$C(u) = \frac{2 \, T(u)}{d(u)(d(u) - 1)} \quad \text{for } d(u) \ge 2 \text{ (otherwise } 0\text{)}$$
* **Global Clustering Coefficient (Transitivity):** The network-wide ratio of closed triplets to all connected triplets:
  $$C_{\text{global}} = \frac{3 \times \text{Total Triangles}}{\sum_{u} \binom{d(u)}{2}}$$

### Key Findings on the Enterprise Traffic Dataset (`510` nodes)

* **Topological Triangle Counting (`Topological`, `min_weight: 1.0`):**
  * Identifies `12` total triangles across the entire graph (`Avg Local CC = 0.003474`, `Global Transitivity = 0.000082`), reflecting a predominantly star-like client-server topology.
  * `Ext_Attacker` participates in all `12` triangles (`degree = 7`, `LocalCC = 0.571429`), followed by perimeter/security appliances `Public_Web_Server`, `VPN_ZTNA`, and `WAF` (`4` triangles each, `LocalCC = 0.400000`), and core servers `AD_Server`, `DB_Server`, `File_Server`, and `SIEM_Log` (`3` triangles each, `LocalCC = 0.000065` due to high degree `304`).
* **Attack Subgraph Triangle Counting (`AttackCount`, `min_weight: 1.0`):**
  * Filtering strictly to edges with at least one attack flow yields `0` triangles (`Avg Local CC = 0.000000`, `Global Transitivity = 0.000000`), indicating that observed attacks occur along direct star/spoke edges (e.g., `Ext_Attacker` with attack degree `7`) rather than closed three-host lateral movement loops.

## Key Features

* **Flexible Edge Qualification (`TriangleWeightBy` & `min_weight`):**
  * `Topological`: Includes all distinct edges regardless of traffic volume.
  * `FlowCount`: Retains edges with `flow_count >= min_weight`.
  * `TotalBytes`: Retains edges with `total_bytes >= min_weight`.
  * `AttackCount`: Retains edges with `attack_count >= min_weight`.
* **Node & Graph Metrics:** Reports per-node triangle counts, degrees, possible triangles, and local clustering coefficients alongside graph-wide average local clustering and global transitivity.
* **Text Reports & PNG Visualizations:** Exports `triangles_topological.txt`, `triangles_attacks.txt`, `triangles_topological_top10.png`, and `triangles_attacks_top10.png`.

## Project Structure

```text
gds_triangles/
├── Cargo.toml               # Package manifest and dependencies
├── README.md                # Module documentation
├── src/
│   ├── lib.rs               # Graph builder, forward triangle counter, report & PNG chart exporters
│   └── main.rs              # CLI entry point for topological and attack-subgraph triangle analysis
└── tests/
    └── triangle_tests.rs    # Integration tests for K4 clique clustering and attack subgraph filtering
```

## Getting Started

### Run Tests

```bash
cargo test
```

### Run the CLI

```bash
cargo run
```

By default, `src/main.rs` loads `../gds_community_detection/data/enterprise_network_traffic_dirty_test.csv` and writes:
* `triangles_topological.txt` and `triangles_topological_top10.png`
* `triangles_attacks.txt` and `triangles_attacks_top10.png`

## Library API Usage

```rust
use gds_triangles::{
    TriangleConfig, TriangleWeightBy, build_traffic_graph, compute_triangles, load_traffic_rows,
    render_triangle_report,
};

fn run_triangles() -> anyhow::Result<()> {
    let rows = load_traffic_rows("../gds_community_detection/data/enterprise_network_traffic_dirty_test.csv")?;
    let graph = build_traffic_graph(&rows);

    let report = compute_triangles(
        &graph,
        &TriangleConfig {
            weight_by: TriangleWeightBy::Topological,
            min_weight: 1.0,
        },
    );

    println!("{}", render_triangle_report(&report, 10));
    Ok(())
}
```

## Author

Radim Közl