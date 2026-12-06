# `gds_node_similarity`

Graph Data Science (GDS) **Node Similarity** (**Jaccard** and **Cosine**) library and CLI in Rust (`edition = "2024"`) for identifying hosts, servers, and devices with similar communication patterns in enterprise network traffic graphs.

## Overview

`gds_node_similarity` ingests network flow CSV records (`Src_Node`, `Dst_Node`, `Fwd_Bytes`, `Bwd_Bytes`, `Label`), aggregates directed node-to-node edges into a `petgraph::DiGraph<NetworkNode, FlowEdge>`, and evaluates pairwise behavioral similarity across nodes.

By combining configurable **similarity metrics** (`Jaccard`, `Cosine`), **neighborhood directions** (`Outgoing`, `Incoming`, `Both`), and **edge weights** (`FlowCount`, `TotalBytes`, `AttackCount`), the tool detects:
* Client or guest devices that contact the exact same set of upstream servers (high outgoing Jaccard similarity).
* Infrastructure servers and perimeter gateways exposed to the same attack sources or traffic profiles (high incoming Cosine similarity).

## Key Features

* **CSV Ingestion & Directed Graph Aggregation:** Parses flow records via `csv` and `serde`, normalizes node names, collapses duplicate `(Src_Node, Dst_Node)` pairs into `FlowEdge` (`flow_count`, `attack_count`, `total_bytes`), and counts any `Label != "Normal"` as an attack.
* **Two Complementary Similarity Metrics:**
  * **Jaccard Similarity (`SimilarityMetric::Jaccard`):** Measures unweighted neighborhood overlap between nodes $u$ and $v$.
  * **Cosine Similarity (`SimilarityMetric::Cosine`):** Measures weighted directional alignment between neighbor weight vectors $\mathbf{w}_u$ and $\mathbf{w}_v$.
* **Flexible Neighborhood & Weighting Controls:**
  * `NeighborDirection::Outgoing` — compares target nodes (`Dst_Node`) contacted by each node.
  * `NeighborDirection::Incoming` — compares source nodes (`Src_Node`) communicating with each node.
  * `NeighborDirection::Both` — combines outgoing and incoming neighbor weights.
  * `SimilarityWeightBy`: `FlowCount`, `TotalBytes`, or `AttackCount`.
* **Filtering & Top-K Ranking:** Supports `min_similarity` thresholding, `top_k` truncation, and `focus_nodes` filtering to restrict comparisons to pairs involving specific hosts of interest.
* **Text Reports & PNG Bar Charts:** Exports tabular rankings (`render_similarity_report`, `write_similarity_report_file`) and clean, spaced `plotters` PNG bar charts (`write_similarity_chart`) with automatic node-name abbreviations (`Guest_Device_1` $\rightarrow$ `G1`, `Public_Web_Server` $\rightarrow$ `PubWeb`, etc.).

## Mathematical Formulation

For each node $u$, a sparse neighbor weight vector $\mathbf{w}_u$ is constructed over adjacent nodes according to the chosen `NeighborDirection` and positive `SimilarityWeightBy`:

### Jaccard Similarity

$$
J(u, v) = \frac{|N(u) \cap N(v)|}{|N(u) \cup N(v)|}
$$

where $N(u) = \{ k \mid w_{u,k} > 0 \}$ is the active neighbor set of node $u$.

### Cosine Similarity

$$
\text{sim}_{\cos}(u, v) = \frac{\sum_{k} w_{u,k}\, w_{v,k}}{\sqrt{\sum_{k} w_{u,k}^2}\;\sqrt{\sum_{k} w_{v,k}^2}}
$$

Both metrics produce scores in $[0.0, 1.0]$, where $1.0$ indicates identical neighbor sets (Jaccard) or identical proportional weight distributions (Cosine).

## Project Structure

```text
gds_node_similarity/
├── Cargo.toml                  # Package manifest and dependencies
├── src/
│   ├── lib.rs                  # CSV loader, graph builder, Jaccard/Cosine engine, report & PNG exporters
│   └── main.rs                 # CLI runner evaluating Outgoing Jaccard & Incoming Attack Cosine similarity
└── tests/
    └── similarity_tests.rs     # Integration tests for Jaccard, Cosine, and config validation
```

### Dependencies

* `anyhow` (`1.0`) — Application-level error context in `src/main.rs`
* `thiserror` (`2.0`) — Typed `SimilarityError` definitions in `src/lib.rs`
* `csv` (`1.3`) & `serde` (`1.0`) — Flexible header-based CSV deserialization
* `petgraph` (`0.8`) — Directed graph representation (`DiGraph`) and incident edge queries
* `plotters` (`0.3`) — PNG bar chart generation
* `rustworkx-core` (`0.18`) & `tempfile` (`3.10`, dev) — Ecosystem compatibility and test utilities

## Getting Started

### Prerequisites

* Rust toolchain supporting `edition = "2024"` and `cargo`
* Input CSV dataset at `../gds_community_detection/data/enterprise_network_traffic_dirty_test.csv` (or update `csv_path` in `src/main.rs`)

### Run Tests

```bash
cargo test
```

The test suite verifies:
1. Nodes with identical outgoing destination sets achieve `Jaccard == 1.0`.
2. Servers with matching incoming attack profiles achieve `Cosine == 1.0`.
3. Invalid `min_similarity` thresholds outside `[0.0, 1.0]` return `SimilarityError::InvalidConfig`.

### Run the CLI

```bash
cargo run
```

By default, `src/main.rs` evaluates all unique node pairs (`129,795` pairs on the enterprise traffic dataset) across two configurations:
1. **Outgoing Jaccard (`FlowCount`, `min_similarity: 0.25`, `top_k: 20`):** Identifies client/guest nodes sharing identical destination sets (`Guest_Device_1` paired with `Guest_Device_10`, `Guest_Device_100`, etc., with `Sim = 1.000000`, `Shared = 2`, `union = 2`).
2. **Incoming Cosine (`AttackCount`, `min_similarity: 0.50`, `top_k: 20`):** Identifies servers and perimeter nodes targeted by the same attack vector (`AD_Server`, `DB_Server`, `File_Server`, `Public_Web_Server`, `SIEM_Log`, `VPN_ZTNA`, `WAF` with `Sim = 1.000000` and individual $L_2$ norms reported in `Detail`).

### Generated Artifacts

Running `cargo run` prints the Top 12 pairs to `stdout` and writes four output files in the working directory:
* `similarity_jaccard_out.txt` — Top 20 node pairs ranked by Outgoing Jaccard similarity (`FlowCount`)
* `similarity_cosine_in_atk.txt` — Top 20 node pairs ranked by Incoming Cosine similarity (`AttackCount`)
* `similarity_jaccard_out_top10.png` — Blue bar chart of the Top 10 Outgoing Jaccard pairs
* `similarity_cosine_in_atk_top10.png` — Green bar chart of the Top 10 Incoming Cosine attack pairs

## Library API Usage

```rust
use gds_node_similarity::{
    NeighborDirection, NodeSimilarityConfig, SimilarityMetric, SimilarityWeightBy,
    build_traffic_graph, compute_node_similarity, load_traffic_rows, render_similarity_report,
};

fn analyze() -> anyhow::Result<()> {
    let rows = load_traffic_rows("data/enterprise_network_traffic_dirty_test.csv")?;
    let graph = build_traffic_graph(&rows);

    let config = NodeSimilarityConfig {
        metric: SimilarityMetric::Cosine,
        direction: NeighborDirection::Both,
        weight_by: SimilarityWeightBy::TotalBytes,
        min_similarity: 0.5,
        top_k: 15,
        focus_nodes: vec!["AD_Server".to_string(), "DB_Server".to_string()],
    };

    let report = compute_node_similarity(&graph, &config)?;
    println!("{}", render_similarity_report(&report, 15));
    Ok(())
}
```

## Error Handling

`compute_node_similarity` and file helpers return `Result<_, SimilarityError>` for:
* `SimilarityError::CsvRead` — Missing input file or malformed CSV record
* `SimilarityError::FileWrite` — Failure writing `.txt` or `.png` output files
* `SimilarityError::InvalidConfig` — `min_similarity` outside `[0.0, 1.0]`

## Author

Radim Közl