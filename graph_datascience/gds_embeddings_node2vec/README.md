# `gds_embeddings_node2vec`

**Node2Vec Biased Random Walk Embeddings** and **Cosine Similarity Nearest-Neighbor** analysis library and CLI in Rust (`edition = "2024"`) built on `petgraph` and `plotters` to map network nodes into a continuous vector space ($\mathbb{R}^d$), identify structurally similar hosts, and uncover perimeter or pivot relationships in enterprise network traffic graphs.

## Overview

`gds_embeddings_node2vec` parses network traffic CSV logs (`Src_Node`, `Dst_Node`, `Fwd_Bytes`, `Bwd_Bytes`, `Label`), constructs a directed `petgraph::DiGraph<NetworkNode, FlowEdge>`, projects the topology into an undirected simple graph, and computes $L_2$-normalized dense embeddings in $\mathbb{R}^d$ without external ML runtimes:

1. **Second-Order Biased Random Walks ($p$, $q$):**
   * **Return Parameter ($p$):** Controls the likelihood of immediately revisiting the previous node ($1 / p$).
   * **In-Out Parameter ($q$):** Governs exploration behavior—$q < 1$ encourages outward, DFS-like structural exploration, whereas $q > 1$ biases walks toward local, BFS-like neighborhoods ($1 / q$).
2. **Distance-Weighted Context & Positive PMI Projection:**
   * Accumulates inverse-distance context co-occurrences across a sliding window of length `window_size`, computes Positive Pointwise Mutual Information ($\text{PPMI}(u, v) = \max(0, \ln \frac{P(u, v)}{P(u)P(v)})$), projects onto a deterministic basis in $\mathbb{R}^d$, and normalizes each node vector to unit $L_2$ norm.
3. **Cosine Similarity Ranking:**
   * Ranks all candidate nodes against a target query node (e.g., `Ext_Attacker`) by cosine similarity:
     $$\text{sim}(u, v) = \frac{\mathbf{z}_u \cdot \mathbf{z}_v}{\|\mathbf{z}_u\|_2 \, \|\mathbf{z}_v\|_2}$$

### Empirical Findings from `Ext_Attacker` (`510` Nodes, `dim = 24`, `p = 1.00`, `q = 0.50`, `25` Walks/Node, `WalkLen = 8`)

* **Strongest Perimeter & Security Boundary Affinity:**
  * `Public_Web_Server` (`CosineSim = 0.768835`) and `WAF` (`CosineSim = 0.764398`) rank #1 and #2, followed by `VPN_ZTNA` at #5 (`0.569943`), reflecting tight structural coupling along the external-facing perimeter.
* **Outward DFS-Like Reach ($q = 0.50$):**
  * With $q < 1$, walks extend beyond immediate gateway hops into internal endpoints, surfacing high structural similarity to workstations and edge devices such as `Staff_PC_276` (`0.605089`), `Staff_PC_78` (`0.591934`), `Guest_Device_80` (`0.566673`), and `IoT_Device_69` (`0.536321`).

## Key Features

* **Pure-Rust Biased Random Walks & PPMI Embeddings:** Zero native C++/Python dependencies; deterministic execution controlled by `Node2VecConfig::seed` (`SplitMix64`).
* **Configurable Exploration Bias (`p`, `q`):** Tune between local structural equivalence ($q > 1$) and broader community/macro-structural similarity ($q < 1$).
* **Text Reports & PNG Visualization:** Exports `embeddings_attacker_neighbors.txt` and `embeddings_attacker_top10.png`.

## Project Structure

```text
gds_embeddings_node2vec/
├── Cargo.toml                        # Package manifest and dependencies
├── README.md                         # Module documentation
├── src/
│   ├── lib.rs                        # Graph builder, biased random walks, PPMI embedding projection, report & PNG exporters
│   └── main.rs                       # CLI entry point querying nearest neighbors to Ext_Attacker
└── tests/
    └── embeddings_tests.rs           # Integration tests for unit-norm embeddings, cosine similarity, and missing-node errors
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

By default, `src/main.rs` loads `./data/enterprise_network_traffic_dirty_test.csv` and writes:
* `embeddings_attacker_neighbors.txt`
* `embeddings_attacker_top10.png`

## Library API Usage

```rust
use gds_embeddings::{
    Node2VecConfig, build_traffic_graph, compute_node2vec_embeddings, load_traffic_rows,
    render_embedding_report,
};

fn run_embeddings() -> anyhow::Result<()> {
    let rows = load_traffic_rows("./data/enterprise_network_traffic_dirty_test.csv")?;
    let graph = build_traffic_graph(&rows);

    let cfg = Node2VecConfig {
        dimension: 24,
        walks_per_node: 25,
        walk_length: 8,
        window_size: 3,
        p: 1.0,
        q: 0.5,
        seed: 42,
    };

    let report = compute_node2vec_embeddings(&graph, &cfg, "Ext_Attacker")?;
    println!("{}", render_embedding_report(&report, 12));
    Ok(())
}
```

## Author

Radim Közl