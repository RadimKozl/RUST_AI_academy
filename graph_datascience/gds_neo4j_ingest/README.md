# GDS Neo4j Ingest (`gds_neo4j_ingest`)

This tutorial module is **Part 1** of the modular Rust Graph Data Science (GDS) pipeline. It reads dirty enterprise network traffic CSV datasets (`train` and `test`), cleans and sanitizes anomalies in Rust, constructs directed traffic graphs with leak-free standardized node features, and idempotently ingests the resulting `:Host` nodes and `:FLOW` relationships into **Neo4j**.

---

## Architecture

```text
Dirty CSVs (train & test)
        │
        ▼  Rust (csv, petgraph)
Cleaned rows + directed graph + 5 standardized node features
        │
        ▼  Async Bolt driver (neo4rs + tokio)
Neo4j Database (`:Host` nodes & `:FLOW` edges with `train`/`test` split)
        │
        ├──► Part 2: GCN Attack Detection (reads from Neo4j, writes `gcn_prob` / `gcn_flagged`)
        ├──► Part 3: GraphSAGE Node Embeddings (`sage_emb`)
        └──► Part 4: Neo4j GDS Analytics (`PageRank`, `Louvain`) back to Rust
```

---

## Project Structure

```text
gds_neo4j_ingest/
├── data/
│   ├── enterprise_network_traffic_dirty_train.csv
│   └── enterprise_network_traffic_dirty_test.csv
├── src/
│   ├── lib.rs          # Core cleaning, graph building, feature scaling, Neo4j helpers
│   └── main.rs         # Async ingestion binary for both train and test splits
├── tests/
│   └── ingest_tests.rs # In-memory unit/integration tests using tempfile
└── Cargo.toml
```

---

## Prerequisites & Environment Variables

Credentials are loaded automatically from a `.env` file (searched in the current directory and parent workspace directories):

```env
NEO4J_URI=bolt://127.0.0.1:7687
NEO4J_USERNAME=neo4j
NEO4J_PASSWORD=your_password
NEO4J_DATABASE=enterprisenetworktraffic
```

---

## Data Cleaning & Graph Schema

### 1. Row Sanitization (`load_and_clean_rows`)
* Drops rows with empty or whitespace-only `Src_Node` or `Dst_Node`.
* Sanitizes missing, negative, `NaN`, or non-finite values in `Fwd_Bytes`, `Bwd_Bytes`, `Fwd_Packets`, `Bwd_Packets`, and `Flag_SYN_Count` to `0.0`.
* Normalizes `Label` to a binary target (`is_attack`: `false` for `Normal`, `true` otherwise).

### 2. Neo4j Schema
* **Nodes (`:Host`)** — enforced with a uniqueness constraint on `name`:
  * `train_*` / `test_*` standardized features:
    * `feat_deg_log` (log undirected degree)
    * `feat_flows_log` (log flow count)
    * `feat_bytes_log` (log total bytes)
    * `feat_packets_log` (log total packets)
    * `feat_syn_ratio` (clamped SYN / packets ratio)
  * `train_label_attack`, `test_label_attack`, `label_attack` (`0.0` or `1.0`)
  * `in_train`, `in_test` (`true`)
* **Relationships (`:FLOW`)** — keyed by `{split: "train" | "test"}` so train and test edges never overwrite each other:
  * `flow_count`, `attack_count`, `total_bytes`

Idempotent batch ingestion uses `UNWIND` + `MERGE` with a default `batch_size` of `500`.

---

## Running Tests

Unit tests validate dirty CSV cleaning, feature finiteness, graph construction, and split path resolution **without** requiring a running Neo4j instance:

```bash
cargo test
```

---

## Running the Ingestion Pipeline

```bash
cargo run
```

Example output:

```text
[train] Cleaned 1256445 -> 1256445 rows | 510 :Host nodes, 2219 :FLOW edges -> Neo4j db 'enterprisenetworktraffic'
[test] Cleaned 112613 -> 112613 rows | 510 :Host nodes, 2219 :FLOW edges -> Neo4j db 'enterprisenetworktraffic'
```

---

## Verification Queries (Neo4j Browser / MCP Server)

```cypher
// Node and relationship counts
MATCH (h:Host) RETURN count(h) AS hosts;
MATCH ()-[r:FLOW]->() RETURN count(r) AS flows;

// Sample graph topology
MATCH (s:Host)-[r:FLOW]->(d:Host) RETURN s, r, d LIMIT 50;

// Hosts involved in attack traffic
MATCH (h:Host)
WHERE h.train_label_attack = 1.0
RETURN h.name
ORDER BY h.name ASC
LIMIT 20;
```

---

## Next Steps

1. **Tutorial 2:** Load `:Host` and `:FLOW` directly from Neo4j, run **GCN** inference (`F1 = 1.0000`, `FP = 0`), and write `gcn_prob` and `gcn_flagged` back to Neo4j.
2. **Tutorial 3:** Generate **GraphSAGE** node embeddings (`sage_emb`) and persist them on `:Host` nodes.
3. **Tutorial 4:** Execute **Neo4j GDS** algorithms (`PageRank`, `Louvain`) and stream the analytical results back into Rust.