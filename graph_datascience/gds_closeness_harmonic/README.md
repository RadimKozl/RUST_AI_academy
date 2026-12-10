# `gds_closeness_harmonic`

**Closeness Centrality** and **Harmonic Centrality** analysis library and CLI in Rust (`edition = "2024"`) built on `petgraph` and `plotters` to measure node proximity, incident spread velocity, and path cost efficiency across enterprise network traffic graphs.

## Overview

`gds_closeness_harmonic` loads network traffic CSV rows (`Src_Node`, `Dst_Node`, `Fwd_Bytes`, `Bwd_Bytes`, `Label`), constructs a directed `petgraph::DiGraph<NetworkNode, FlowEdge>`, runs Dijkstra shortest-path distance searches from each node, and ranks nodes by proximity:

* **Closeness Centrality (`closeness`):** Computes the reciprocal of average shortest-path distance weighted by reachability fraction $r_u / (N - 1)$:

$$C_C(u) = \frac{r_u}{N - 1} \cdot \frac{r_u}{\sum_{v \neq u, \, d(u,v) < \infty} d(u, v)}$$

* **Harmonic Centrality (`harmonic`):** Sums reciprocal shortest-path distances over all reachable nodes and assigns $0$ to unreachable pairs ($1 / \infty = 0$):

$$C_H(u) = \frac{1}{N - 1} \sum_{v \neq u, \, d(u,v) < \infty} \frac{1}{d(u, v)}$$

### Key Findings on the Enterprise Traffic Dataset (`510` nodes)

* **Topological Proximity (`Uniform`, `undirected: true`):** `ISP_A` and `ISP_B` rank highest (`Harmonic = 0.989849`, `Closeness = 0.975096`, `Reachable = 509`, `AvgDist = 1.025540`), followed by core servers (`AD_Server`, `DB_Server`, `File_Server`, `SIEM_Log` at `Harmonic = 0.733137`, `AvgDist = 1.795678`) and staff workstations (`Staff_PC_*` at `Harmonic = 0.505894`, `AvgDist = 1.988212`).
* **Flow-Weighted Proximity (`FlowCount`, `undirected: true`):** Using inverse edge cost $\text{cost} = 1 / \text{flow\_count}$, high-volume gateway links keep `ISP_A` (`Harmonic = 69.490285`) and `ISP_B` (`Harmonic = 68.423465`) at the top while elevating chatty edge endpoints such as `IoT_Device_34` (`44.006244`) and `Guest_Device_18` (`43.442270`).

## Key Features

* **Configurable Distance Weighting (`ProximityWeightBy`):**
  * `Uniform`: Unit hop cost ($1.0$).
  * `FlowCount`: Inverse flow cost ($1 / \text{flow\_count}$ for positive flow counts).
  * `TotalBytes`: Inverse byte-volume cost ($1 / \text{total\_bytes}$ for positive byte totals).
  * `AttackCount`: Inverse attack-flow cost ($1 / \text{attack\_count}$ for positive attack counts).
* **Directed & Undirected Traversal:** Toggle between undirected (`undirected: true`) and directed (`undirected: false`) shortest-path evaluation, safely handling unreachable nodes (`avg_distance: None`, `closeness: 0.0`, `harmonic: 0.0`).
* **Text Reports & PNG Visualizations:** Generates `proximity_uniform.txt`, `proximity_flows.txt`, `proximity_uniform_top10.png`, and `proximity_flows_top10.png`.

## Project Structure

```text
gds_closeness_harmonic/
├── Cargo.toml                        # Package manifest and dependencies
├── README.md                         # Module documentation
├── src/
│   ├── lib.rs                        # Graph builder, Dijkstra proximity engine, report & PNG chart exporters
│   └── main.rs                       # CLI entry point for Uniform and FlowCount proximity analysis
└── tests/
    └── closeness_harmonic_tests.rs   # Unit/integration tests for star hubs and unreachable nodes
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

By default, `src/main.rs` reads `../gds_community_detection/data/enterprise_network_traffic_dirty_test.csv` and writes:
- `proximity_uniform.txt` and `proximity_uniform_top10.png`
- `proximity_flows.txt` and `proximity_flows_top10.png`

## Library API Usage

```rust
use gds_closeness_harmonic::{
    ProximityConfig, ProximityWeightBy, build_traffic_graph, compute_closeness_harmonic,
    load_traffic_rows, render_proximity_report,
};

fn run_proximity() -> anyhow::Result<()> {
    let rows = load_traffic_rows("../gds_community_detection/data/enterprise_network_traffic_dirty_test.csv")?;
    let graph = build_traffic_graph(&rows);

    let report = compute_closeness_harmonic(
        &graph,
        &ProximityConfig {
            weight_by: ProximityWeightBy::Uniform,
            undirected: true,
        },
    );

    println!("{}", render_proximity_report(&report, 10));
    Ok(())
}
```

## Author

Radim Közl