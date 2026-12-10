# `gds_kcore`

**K-Core Decomposition** and **Node Coreness** analysis library and CLI in Rust (`edition = "2024"`) built on `petgraph` and `plotters` to isolate densely connected backbone infrastructure from peripheral client and guest endpoints in enterprise network traffic graphs.

## Overview

`gds_kcore` parses network traffic CSV logs (`Src_Node`, `Dst_Node`, `Fwd_Bytes`, `Bwd_Bytes`, `Label`), constructs a directed `petgraph::DiGraph<NetworkNode, FlowEdge>`, projects qualifying links into an undirected simple graph, and iteratively peels low-degree shells to compute each node's **coreness** ($k$):

- **K-Core ($k$-core):** The maximal subgraph in which every retained node has at least $k$ active neighbors within that subgraph.
- **Node Coreness ($k$):** The highest shell index $k$ to which a node belongs before being peeled away. Higher coreness identifies resilient, tightly coupled core infrastructure, whereas lower coreness exposes edge devices and peripheral hosts.

### Key Findings on the Enterprise Traffic Dataset (`510` nodes)

- **Topological K-Core (`Topological`, `min_weight: 1.0`):**
  - Reaches `Max Coreness = 6` (`Innermost Core Size = 306`), retaining core gateways (`ISP_A`, `ISP_B`), core servers (`AD_Server`, `DB_Server`, `File_Server`, `SIEM_Log`), and all `300` staff workstations (`Staff_PC_*`, each connected to 6 core nodes).
  - Shell `k = 5` captures `4` perimeter/security nodes (`Ext_Attacker`, `Public_Web_Server`, `VPN_ZTNA`, `WAF`), while shell `k = 2` isolates all `200` guest endpoints (`Guest_Device_*`) connected only to external ISP gateways.
- **Flow-Thresholded K-Core (`FlowCount`, `min_weight: 200.0`):**
  - Filtering out low-volume edges (`flow_count < 200`) drops all `503` client/guest endpoints and `Ext_Attacker` to `coreness = 0`.
  - Only **7 core servers and security appliances** survive in the innermost `3`-core (`k = 3`): `Public_Web_Server`, `VPN_ZTNA`, `WAF`, `AD_Server`, `DB_Server`, `File_Server`, and `SIEM_Log`.

## Key Features

- **Flexible Edge Qualification (`KCoreWeightBy` & `min_weight`):**
  - `Topological`: Includes all distinct edges regardless of volume.
  - `FlowCount`: Retains edges with `flow_count >= min_weight`.
  - `TotalBytes`: Retains edges with `total_bytes >= min_weight`.
  - `AttackCount`: Retains edges with `attack_count >= min_weight`.
- **Shell & Node Summaries:** Reports descending core shell breakdowns (`CoreShellSummary`) alongside per-node coreness and initial neighbor counts (`NodeCoreness`).
- **Text Reports & PNG Visualizations:** Exports `kcore_topological.txt`, `kcore_flows_min200.txt`, `kcore_topological_top10.png`, and `kcore_flows_min200_top10.png`.

## Project Structure

```text
gds_kcore/
├── Cargo.toml               # Package manifest and dependencies
├── README.md                # Module documentation
├── src/
│   ├── lib.rs               # Graph builder, k-core peeling engine, report & PNG chart exporters
│   └── main.rs              # CLI entry point for topological and flow-thresholded k-core analysis
└── tests/
    └── kcore_tests.rs       # Integration tests for shell peeling and min_weight filtering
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
- `kcore_topological.txt` and `kcore_topological_top10.png`
- `kcore_flows_min200.txt` and `kcore_flows_min200_top10.png`

## Library API Usage

```rust
use gds_kcore::{
    KCoreConfig, KCoreWeightBy, build_traffic_graph, compute_kcore, load_traffic_rows,
    render_kcore_report,
};

fn run_kcore() -> anyhow::Result<()> {
    let rows = load_traffic_rows("../gds_community_detection/data/enterprise_network_traffic_dirty_test.csv")?;
    let graph = build_traffic_graph(&rows);

    let report = compute_kcore(
        &graph,
        &KCoreConfig {
            weight_by: KCoreWeightBy::FlowCount,
            min_weight: 200.0,
        },
    );

    println!("{}", render_kcore_report(&report, 10));
    Ok(())
}
```

## Author

Radim Közl