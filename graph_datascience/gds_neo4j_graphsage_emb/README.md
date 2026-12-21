# gds_neo4j_graphsage_emb

A Rust-based **GraphSAGE** node embedding and inference pipeline (Tutorial 3) that loads network host graphs (`:Host` nodes and `:FLOW` edges) from **Neo4j**, computes **10-dimensional L2-normalized node embeddings** using trained **MLIR-exported weights**, evaluates attack-detection metrics, and writes embeddings and predictions (`sage_emb`, `sage_prob`, `sage_flagged`) back to Neo4j in batches.

## Project Structure

```text
gds_neo4j_graphsage_emb/
├── model/
│   └── trained_sage_model.mlir   # Trained GraphSAGE weights (10x10 projection, b_out = -0.28227414)
├── src/
│   ├── lib.rs                    # Neo4j I/O, MLIR parser, mean aggregator, ReLU + L2 norm, metrics
│   └── main.rs                   # CLI entrypoint
├── tests/
│   └── sage_emb_tests.rs         # Unit & integration tests (MLIR parsing, unit norm, metrics)
├── Cargo.toml
└── Cargo.lock
```

## Model Architecture

The pipeline parses `%w_proj` (`10x10`), `%w_out` (`10`), and `%b_out` (`-0.28227414`) directly from `model/trained_sage_model.mlir`:

1. **Mean neighborhood aggregation (undirected `:FLOW`):**
   $$\mathbf{h}_{\mathcal{N}(v)} = \frac{1}{|\mathcal{N}(v)|} \sum_{u \in \mathcal{N}(v)} \mathbf{x}_u$$
   *(If a node has no neighbors in the current split, it falls back to its own feature vector $\mathbf{x}_v$.)*
2. **Concatenation:**
   $$\mathbf{c}_v = [\mathbf{x}_v \,\|\, \mathbf{h}_{\mathcal{N}(v)}] \in \mathbb{R}^{10}$$
3. **Linear projection + ReLU activation:**
   $$\mathbf{z}_v = \text{ReLU}(\mathbf{c}_v W_{\text{proj}}) \in \mathbb{R}^{10}$$
4. **L2 Normalization (stored as `sage_emb`):**
   $$\mathbf{e}_v = \frac{\mathbf{z}_v}{\|\mathbf{z}_v\|_2}$$
5. **Classification head (for evaluation):**
   $$\hat{y}_v = \sigma(\mathbf{e}_v \cdot \mathbf{w}_{\text{out}} + b_{\text{out}})$$

> **Important Note (ReLU Alignment Fix):** During integration, omitting `ReLU` (`.max(0.0)`) before L2 normalization caused negative activations to distort the unit vector and dot product, resulting in `FN = 1` (`Ext_Attacker` dropped to `0.4931`). Applying `.max(0.0)` before `l2_normalize` aligns inference exactly with the training forward pass and raises `Recall` to `1.0000`.

## Configuration

Create a `.env` file in the project root (or a parent directory):

```env
NEO4J_URI=bolt://localhost:7687
NEO4J_USERNAME=neo4j
NEO4J_PASSWORD=your_password
NEO4J_DATABASE=enterprisenetworktraffic
SAGE_THRESHOLD=0.50
SAGE_BATCH_SIZE=500
# Optional override:
# SAGE_MLIR_PATH=model/trained_sage_model.mlir
```

## Usage

### Run Tests

```powershell
cargo test
```

### Run Embedding & Inference Pipeline

Run on the `test` split (recommended to avoid mixing `train` and `test` edges):

```powershell
cargo run -- --split test
```

You can also pass a custom MLIR file via CLI:

```powershell
cargo run -- --split test --mlir model/trained_sage_model.mlir
```

## Verified Results

Output from running on the `enterprisenetworktraffic` database (`--split test`, after the ReLU + L2 fix):

```text
GraphSAGE (mlir:model/trained_sage_model.mlir) on db 'enterprisenetworktraffic'
(hosts=510, edges=2219, emb_dim=10, written=510, threshold=0.50):
TP=8, FP=2, FN=0, TN=500, Precision=0.8000, Recall=1.0000, F1=0.8889
```

### Analysis of Remaining False Positives (`FP = 2`)

| Host | `sage_prob` | `gcn_prob` | Degree (`test`) | Notes |
| :--- | :---: | :---: | :---: | :--- |
| `ISP_B` | `0.6859` | `0.0077` | `500` | High-degree transit hub |
| `ISP_A` | `0.6858` | `0.0077` | `500` | High-degree transit hub |

* All **8 attack hosts** (including `Ext_Attacker`) are correctly detected (`Recall = 1.0000`, `FN = 0`).
* The two false positives (`ISP_A`, `ISP_B`) are massive transit hubs (`deg = 500`, `flows_log ≈ 9.21–9.24`) whose unweighted mean neighborhood aggregation pushes them above `0.50` in this model.
* For binary attack alerting in Neo4j, prefer **`gcn_flagged`** (`F1 = 1.0000`), while using **`sage_emb`** for similarity search, clustering, and k-NN analysis.

## Verify Embeddings & Similarity in Neo4j

Switch to the `enterprisenetworktraffic` database in Neo4j Desktop.

### 1. Check Embedding Dimensions & L2 Unit Norm

```cypher
MATCH (h:Host)
WHERE h.sage_emb IS NOT NULL
RETURN h.name AS name,
       size(h.sage_emb) AS len,
       round(reduce(s = 0.0, x IN h.sage_emb | s + x * x) * 10000) / 10000 AS l2_sq
ORDER BY name
LIMIT 10;
```

### 2. Inspect False Positives vs. GCN

```cypher
MATCH (h:Host)
WHERE h.sage_flagged = true
  AND coalesce(h.test_label_attack, h.label_attack, 0.0) = 0.0
RETURN h.name AS name,
       round(h.sage_prob * 10000) / 10000 AS sage_prob,
       round(h.gcn_prob * 10000) / 10000 AS gcn_prob,
       h.sage_emb[0..4] AS sage_emb_head
ORDER BY h.sage_prob DESC;
```

### 3. Cosine Similarity / k-NN Search Around `Ext_Attacker`

```cypher
MATCH (a:Host {name: "Ext_Attacker"}), (b:Host)
WHERE a <> b AND a.sage_emb IS NOT NULL AND b.sage_emb IS NOT NULL
WITH b, reduce(dot = 0.0, i IN range(0, size(a.sage_emb)-1) | dot + a.sage_emb[i] * b.sage_emb[i]) AS cosine_sim
RETURN b.name AS candidate,
       coalesce(b.test_label_attack, b.label_attack, 0.0) AS label_attack,
       round(b.sage_prob * 10000) / 10000 AS sage_prob,
       round(cosine_sim * 10000) / 10000 AS cosine_sim
ORDER BY cosine_sim DESC
LIMIT 10;
```

## License

MIT