# `gds_link_prediction`

**Link Prediction** (**Common Neighbors** & **Adamic-Adar Index**) and **Random Walk Reachability** analysis library and CLI in Rust (`edition = "2024"`) built on `petgraph` and `plotters` to estimate unobserved or future network connections, predict likely attacker pivot targets, and audit missing security policies in enterprise network traffic graphs.

## Overview

`gds_link_prediction` parses network traffic CSV logs (`Src_Node`, `Dst_Node`, `Fwd_Bytes`, `Bwd_Bytes`, `Label`), constructs a directed `petgraph::DiGraph<NetworkNode, FlowEdge>`, projects the topology into an undirected simple graph, and evaluates all currently unconnected target candidates $v \notin N(u) \cup \{u\}$ from a chosen source node $u$ (e.g., `Ext_Attacker`) using two complementary paradigms:

1. **Local Neighborhood Similarity (2-Hop Structural Overlap):**

   * **Common Neighbors (**$CN(u, v)$**):** Counts shared direct neighbors between $u$ and $v$:
     

     $$
     CN(u, v) = \vert{}N(u) \cap N(v)\vert{}
     $$

   * **Adamic-Adar Index (**$AA(u, v)$**):** Weights each shared neighbor $w$ inversely by the logarithm of its degree, penalizing high-degree hubs in favor of more specific shared infrastructure:
     

     $$
     AA(u, v) = \sum_{w \in N(u) \cap N(v)} \frac{1}{\ln(\deg(w))}
     $$

2. **Multi-Step Random Walk Reachability:**

   * Simulates deterministic-seed (`SplitMix64`) random walks starting at source $u$ for `max_steps` hops across `walks_per_node` trials, measuring the empirical visit probability $RW(u \to v)$ across multi-hop network paths.

### Side-by-Side Findings from `Ext_Attacker` (`502` Unconnected Candidates, `1000` Walks, `4` Steps)

* **Ranked by Adamic-Adar / Common Neighbors:**

  * Corporate workstations (`Staff_PC_125`, `Staff_PC_51`, `Staff_PC_277`, `Staff_PC_53`, `Staff_PC_56`, `Staff_PC_6`, etc.) tie at the top with `CN = 4` and `AdamicAdar = 0.699664`, because they share the exact same four core servers (`AD_Server`, `DB_Server`, `File_Server`, `SIEM_Log`) with `Ext_Attacker`.

  * `ISP_A` and `ISP_B` score `CN = 0` and `AdamicAdar = 0.000000` because `Ext_Attacker` does not share a direct 1-hop neighbor with them.

* **Ranked by Random Walk Probability:**

  * `ISP_A` (`RW_Prob = 0.038750`) and `ISP_B` (`RW_Prob = 0.038250`) rank #1 and #2 because multi-step random walks traverse intermediate servers into the high-degree ISP backbone, followed by `Staff_PC_125` (`0.003250`) and `Staff_PC_51` (`0.002750`).

* **Operational Takeaway:** Combining both rankings highlights both **structurally similar internal targets** (via Adamic-Adar) and **high-probability multi-hop traversal targets** (via Random Walk).

## Key Features

* **Dual-Strategy Comparison (`LinkPredictionReport`):** Produces both `predictions` (ranked by Adamic-Adar and Common Neighbors) and `rw_predictions` (ranked by Random Walk visit probability) in a single pass.

* **Reproducible Random Walks:** Uses a fast, dependency-free `SplitMix64` PRNG seeded via `LinkPredictionConfig::seed`.

* **Text Reports & Dual PNG Charts:** Exports `link_prediction_attacker.txt`, `link_prediction_attacker_top10.png` (Adamic-Adar), and `random_walk_attacker_top10.png` (Random Walk reach).

## Project Structure

```
gds_link_prediction/
├── Cargo.toml                        # Package manifest and dependencies
├── README.md                         # Module documentation
├── src/
│   ├── lib.rs                        # Graph builder, Adamic-Adar/CN & Random Walk engines, report & PNG exporters
│   └── main.rs                       # CLI entry point comparing link prediction strategies from Ext_Attacker
└── tests/
    └── link_prediction_tests.rs      # Integration tests for wedge Adamic-Adar scoring and missing-source error handling

```

## Getting Started

### Run Tests

```
cargo test

```

### Run the CLI

```
cargo run

```

By default, `src/main.rs` loads `../gds_community_detection/data/enterprise_network_traffic_dirty_test.csv` and writes:

* `link_prediction_attacker.txt`

* `link_prediction_attacker_top10.png`

* `random_walk_attacker_top10.png`

## Library API Usage

```
use gds_link_prediction::{
    LinkPredictionConfig, build_traffic_graph, compute_link_predictions, load_traffic_rows,
    render_link_prediction_report,
};

fn run_link_prediction() -> anyhow::Result<()> {
    let rows = load_traffic_rows("../gds_community_detection/data/enterprise_network_traffic_dirty_test.csv")?;
    let graph = build_traffic_graph(&rows);

    let cfg = LinkPredictionConfig {
        source_node: "Ext_Attacker".to_string(),
        walks_per_node: 1000,
        max_steps: 4,
        seed: 42,
    };

    let report = compute_link_predictions(&graph, &cfg)?;
    println!("{}", render_link_prediction_report(&report, 10));
    Ok(())
}

```

## Author

Radim Közl