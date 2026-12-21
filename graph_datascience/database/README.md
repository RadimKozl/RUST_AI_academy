# Dataset Documentation: Cybersecurity Architecture Traffic Simulation

- **Source:** Kaggle — [Cybersecurity Architecture Traffic Simulation](https://www.kaggle.com/datasets/chovyxu/cybersecurity-architecture-traffic-simulation)
- **Focused File:** `enterprise_network_traffic_dirty_test.csv`
- **Target Graph Database:** Neo4j (`enterprisenetworktraffic`, GDS `v2026.07.0`)
- **Pipeline Context:** Rust graph analytics & GNN inference workspace (GCN, GraphSAGE, PageRank, Louvain, FastRP)

## 1. Overview

This dataset contains simulated enterprise network flow records designed for cybersecurity architecture analysis, graph-based anomaly detection, and Graph Neural Network (GNN) benchmarking. Each row represents traffic between a source host (`Src_Node`) and a destination host (`Dst_Node`), accompanied by volume/packet counters, TCP flag statistics, and a traffic label (`Normal` vs. attack classes).

The `enterprise_network_traffic_dirty_test.csv` split represents the **test/evaluation slice** containing realistic data-quality imperfections (such as missing/null values, formatting noise, or unnormalized distributions) that must be handled before or during ingestion into Neo4j and Rust feature pipelines.

## 2. Graph Representation in `enterprisenetworktraffic`

When mapped into the Neo4j property graph used across the Rust tutorials:

- **Nodes (`:Host`):** Unique endpoints aggregated from `Src_Node` and `Dst_Node` (510 hosts in the verified workspace runs, including core servers, perimeter devices, transit hubs `ISP_A` / `ISP_B`, `Ext_Attacker`, staff endpoints, and guest devices).
- **Relationships (`:FLOW`):** Directed flow records between hosts (with optional `split` metadata such as `train` / `test`, yielding 2,219 split edges in `test` evaluation and 8,876 undirected projected relationships in full GDS `enterprise_traffic_gds` runs).

## 3. Expected Schema & Feature Mapping

Exact column names can vary slightly between Kaggle exports and dirty splits; defensive parsing (`Option<f64>`, trimming, and `coalesce` fallbacks in Cypher) is recommended.

| Column / Concept | Type | Role in Pipeline | Notes / Cleaning |
| :--- | :--- | :--- | :--- |
| `Src_Node` | `String` | Source `:Host` identifier | Trim whitespace; drop empty/malformed IDs |
| `Dst_Node` | `String` | Target `:Host` identifier | Trim whitespace; drop empty/malformed IDs |
| `Fwd_Bytes` | `Float?` | Forward byte volume | Clamp negatives / default `0.0` if missing |
| `Bwd_Bytes` | `Float?` | Backward byte volume | Clamp negatives / default `0.0` if missing |
| `Fwd_Packets` | `Float?` | Forward packet count | Clamp negatives / default `0.0` if missing |
| `Bwd_Packets` | `Float?` | Backward packet count | Clamp negatives / default `0.0` if missing |
| `Flag_SYN_Count` | `Float?` | SYN flag counter | Used to derive `syn_ratio` |
| `Label` | `String` | Ground-truth class (`Normal` vs. attack) | Mapped to binary attack indicator in evaluation |

### Derived Node Features (5D GNN Input)

In the Rust GNN pipelines, host-level features are aggregated from flows and undirected degree, log-transformed (`ln1p`), and standardized:

1. `feat_deg_log` — log-scaled host degree
2. `feat_flows_log` — log-scaled total flow count
3. `feat_bytes_log` — log-scaled total bytes (`Fwd_Bytes + Bwd_Bytes`)
4. `feat_packets_log` — log-scaled total packets (`Fwd_Packets + Bwd_Packets`)
5. `feat_syn_ratio` — clamped ratio of SYN flags to total packets

## 4. "Dirty" Data Characteristics & Leakage Prevention

- **Missing / Noisy Counters:** Use `Option<f64>` during CSV deserialization and `coalesce(..., 0.0)` in Neo4j queries so dirty rows do not abort ingestion.
- **Label & Split Hygiene:** Keep `test` evaluation labels (`test_label_attack` / `label_attack`) strictly separate from input features to avoid target leakage.
- **Hub Effects in Graph Topology:** High-degree transit nodes (`ISP_A`, `ISP_B`) strongly influence unweighted mean neighborhood aggregation in GraphSAGE (`sage_prob ≈ 0.6858–0.6859`), whereas GCN (`gcn_prob = 0.0077`) and Louvain community detection (community `104` vs. attack community `206`) help separate benign hubs from compromised infrastructure.

## 5. Recommended Neo4j Sanity Checks

```cypher
// Count hosts and test-split FLOW edges
MATCH (h:Host)
OPTIONAL MATCH ()-[r:FLOW {split: "test"}]-()
RETURN count(DISTINCT h) AS hosts, count(DISTINCT r) AS test_flow_edges;
```

```cypher
// Check for missing core features on :Host
MATCH (h:Host)
WHERE h.feat_flows_log IS NULL OR h.feat_bytes_log IS NULL OR h.feat_syn_ratio IS NULL
RETURN count(h) AS hosts_missing_features;
```

## 6. Attribution & License

- Refer to the [Kaggle dataset page](https://www.kaggle.com/datasets/chovyxu/cybersecurity-architecture-traffic-simulation) for exact terms of use, citation requirements, and license details.
