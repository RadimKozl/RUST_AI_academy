# gds_neo4j_gcn_infer

A Rust-based Graph Convolutional Network (GCN) inference pipeline that loads network host graphs (`:Host` nodes and `:FLOW` edges) from **Neo4j**, executes forward inference using trained **MLIR-exported weights**, evaluates classification metrics, and writes predictions (`gcn_prob`, `gcn_flagged`) back to Neo4j in batches.

## Project Structure

```text
gds_neo4j_gcn_infer/
├── model/
│   └── trained_gcn_model.mlir   # Trained GCN weights (5 -> 10 -> 1, b_out = -1.41381788)
├── src/
│   ├── lib.rs                   # Neo4j I/O, MLIR/JSON weight parsers, GCN forward pass & metrics
│   └── main.rs                  # CLI entrypoint
├── tests/
│   └── gcn_infer_tests.rs       # Unit & integration tests (MLIR parsing, propagation, metrics)
├── Cargo.toml
└── Cargo.lock
```

## Model Architecture

The pipeline parses `%w_proj` (`5x10`), `%w_out` (`10x1`), and `%b_out` directly from `model/trained_gcn_model.mlir` (with an optional fallback to JSON weights or built-in MLIR weights):

1. **Linear projection:** $XW = X \cdot W_{\text{proj}}$
2. **Symmetric graph propagation:** $H = \hat{D}^{-1/2} (A + I) \hat{D}^{-1/2} (XW)$
3. **Classification head:** $\hat{y} = \sigma(H \cdot w_{\text{out}} + b_{\text{out}})$

## Configuration

Create a `.env` file in the project root (or a parent directory):

```env
NEO4J_URI=bolt://localhost:7687
NEO4J_USERNAME=neo4j
NEO4J_PASSWORD=your_password
NEO4J_DATABASE=enterprisenetworktraffic
GCN_THRESHOLD=0.50
# Optional overrides:
# GCN_MLIR_PATH=model/trained_gcn_model.mlir
# GCN_WEIGHTS_PATH=path/to/weights.json
```

## Usage

### Run Tests

```bash
cargo test
```

### Run Inference

Run on the `test` split (recommended to avoid mixing `train` and `test` edges):

```bash
cargo run -- --split test
```

You can also specify a custom MLIR or JSON weights file via CLI flags:

```bash
cargo run -- --split test --mlir model/trained_gcn_model.mlir
cargo run -- --split test --weights path/to/weights.json
```

## Verified Results

Output from running on the `enterprisenetworktraffic` database (`--split test`):

```text
Trained GCN inference (mlir:model/trained_gcn_model.mlir) on db 'enterprisenetworktraffic'
(hosts=510, edges=2219, threshold=0.50):
flagged=8, TP=8, FP=0, FN=0, TN=502, Precision=1.0000, Recall=1.0000, F1=1.0000
```

## Verify Predictions in Neo4j

Switch to the `enterprisenetworktraffic` database in Neo4j Desktop and run:

```cypher
MATCH (h:Host)
WHERE h.gcn_flagged = true
RETURN h.name AS name,
       round(h.gcn_prob * 10000) / 10000 AS gcn_prob,
       coalesce(h.test_label_attack, h.label_attack, 0.0) AS label_attack
ORDER BY h.gcn_prob DESC, h.name ASC;
```

## License

MIT