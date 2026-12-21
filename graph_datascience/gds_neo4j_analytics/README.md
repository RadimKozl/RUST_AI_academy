# gds_neo4j_analytics

A Rust pipeline (Tutorial 4) that integrates **Neo4j Graph Data Science (GDS v2026.07.0)** with typed Rust analytics structs. It projects the `:Host` / `:FLOW` traffic graph (`enterprise_traffic_gds`), executes **PageRank**, **Louvain** community detection, and **FastRP** structural embeddings (`dim = 16`), writes results back to Neo4j, and loads hybrid metrics (including `gcn_prob` and `sage_prob`) back into Rust for ranking and community summaries.

## Project Structure

```
gds_neo4j_analytics/
├── src/
│   ├── lib.rs                    # GDS projection, PageRank/Louvain/FastRP writers, Rust structs
│   └── main.rs                   # CLI entrypoint and summary reporting
├── tests/
│   └── gds_analytics_tests.rs    # Unit tests for ranking and community aggregation
├── Cargo.toml
└── Cargo.lock
```

## Pipeline Overview

1. **Connectivity & GDS Check:** Verifies Neo4j connection on `enterprisenetworktraffic` and checks `gds.version()`.
2. **Idempotent Graph Projection:** Drops any existing `enterprise_traffic_gds` projection and projects `:Host` nodes with undirected `:FLOW` relationships.
3. **GDS Algorithms (`write` mode):**
   * **PageRank** (`maxIterations: 20`, `dampingFactor: 0.85`) $\rightarrow$ `h.gds_pagerank`
   * **Louvain** $\rightarrow$ `h.gds_louvain`
   * **FastRP** (`embeddingDimension: 16`, `iterationWeights: [0.0, 1.0, 0.7, 0.4]`) $\rightarrow$ `h.gds_fastrp`
4. **Rust Deserialization & Hybrid Summary:** Fetches `HostAnalyticsRow` records combining GDS metrics with GNN probabilities (`gcn_prob`, `sage_prob`) and computes `CommunityStats`.
5. **Cleanup:** Drops the in-memory GDS projection after reporting.

## Configuration

Create a `.env` file in the project root (or a parent directory):

```env
NEO4J_URI=bolt://localhost:7687
NEO4J_USERNAME=neo4j
NEO4J_PASSWORD=your_password
NEO4J_DATABASE=enterprisenetworktraffic
GDS_GRAPH_NAME=enterprise_traffic_gds
GDS_FASTRP_DIM=16
GDS_RUN_FASTRP=true
GDS_TOP_K=10
```

## Usage

### Run Tests

```powershell
cargo test
```

### Run GDS Analytics Pipeline

```powershell
cargo run
```

Optional split argument (when split-filtered projection is supported by your GDS setup):

```powershell
cargo run -- --split test
```

## Verified Results

Verified output on `enterprisenetworktraffic` (`GDS v2026.07.0`, `510` hosts, `8876` undirected projected relationships):

* **Louvain Communities:** Clean separation into **2 communities** with zero attack leakage:
  * `comm=206`: `8` hosts, `8` attacks (`avg_pr = 14.329980`)
  * `comm=104`: `502` hosts, `0` attacks (`avg_pr = 0.748193`)
* **Transit Hubs vs. Attack Targets:** `ISP_A` and `ISP_B` lead PageRank (`56.567038`) inside community `104` with low `gcn_prob` (`0.0077`), confirming they are benign hubs rather than compromised hosts.

### Attack Community (`comm = 206`) Breakdown

| Host | `pagerank` | `gcn_prob` | `sage_prob` | `fastrp_dim` | Role |
| :--- | :---: | :---: | :---: | :---: | :--- |
| `AD_Server` | `28.0648` | `0.9837` | `0.6883` | `16` | Core infrastructure |
| `DB_Server` | `28.0648` | `0.9837` | `0.6884` | `16` | Core infrastructure |
| `File_Server` | `28.0648` | `0.9837` | `0.6884` | `16` | Core infrastructure |
| `SIEM_Log` | `28.0648` | `0.9837` | `0.6884` | `16` | Core infrastructure |
| `Ext_Attacker` | `0.7374` | `0.8379` | `0.5032` | `16` | External attacker |
| `Public_Web_Server` | `0.5477` | `0.5948` | `0.6888` | `16` | Edge / perimeter |
| `VPN_ZTNA` | `0.5477` | `0.5955` | `0.6888` | `16` | Edge / perimeter |
| `WAF` | `0.5477` | `0.5941` | `0.6888` | `16` | Edge / perimeter |

## Verify in Neo4j

### Inspect Attack Community (`206`) & FastRP Dimensions

```cypher
MATCH (h:Host)
WHERE h.gds_louvain = 206
RETURN h.name AS name,
       round(h.gds_pagerank * 10000) / 10000 AS pagerank,
       round(h.gcn_prob * 10000) / 10000 AS gcn_prob,
       round(h.sage_prob * 10000) / 10000 AS sage_prob,
       size(h.gds_fastrp) AS fastrp_dim
ORDER BY pagerank DESC, name ASC;
```

### Compare Top Hubs vs. Attack Hosts

```cypher
MATCH (h:Host)
WHERE h.name IN ["ISP_A", "ISP_B", "AD_Server", "Ext_Attacker"]
RETURN h.name AS name,
       h.gds_louvain AS community,
       round(h.gds_pagerank * 10000) / 10000 AS pagerank,
       round(h.gcn_prob * 10000) / 10000 AS gcn_prob,
       round(h.sage_prob * 10000) / 10000 AS sage_prob
ORDER BY pagerank DESC;
```

## License

MIT