# `gds_temporal`

**Temporal & Streaming Graph Analytics** library and CLI in Rust (`edition = "2024"`) built on `petgraph` and `plotters` to process enterprise network traffic streams incrementally, track sliding-window activity, detect episodic attack bursts across discrete time buckets, and measure cumulative graph growth.

## Overview

`gds_temporal` processes sequential network flow records (`Src_Node`, `Dst_Node`, `Fwd_Bytes`, `Bwd_Bytes`, `Label`) as an ordered event stream rather than a single static snapshot:

1. **Sliding Active Window (`sliding_window_events`):**
   * Maintains an $O(1)$ amortized `VecDeque` window of the most recent events (`default = 200`), tracking active nodes, active edges, and the rolling attack ratio (`window_attack_ratio`) at each step.
2. **Discrete Time-Bucket Snapshots (`bucket_size`):**
   * Partitions the stream into consecutive windows (`default = 250` events per bucket), computing per-bucket active nodes, active edges, first-seen edges (`NewEdges`), attack event counts (`Attacks`), and total transferred bytes (`TotalBytes`).
3. **Cumulative Temporal Graph (`active_edges_after_event`):**
   * Annotates each directed edge in `petgraph::DiGraph<NetworkNode, FlowEdge>` with `last_event_idx` to query cumulative edge activity at any point in the stream.

### Empirical Findings (`112,613` Events, `sliding_win = 200`, `bucket = 250`, `451` Buckets)

* **Peak Attack Window:**
  * Across `451` discrete buckets, attack density peaks in **Bucket `#421`**, with distinct episodic attack bursts occurring throughout the stream (e.g., Bucket `#9` with `45` attacks, Bucket `#219` with `44` attacks, Bucket `#21` with `42` attacks, Bucket `#53` with `41` attacks, and Bucket `#18` with `32` attacks).
* **Rapid Topology Stabilization:**
  * Bucket `#0` (`0..249`) introduces `205` first-seen edges across `177` active nodes (`14,866,480` bytes). New edge discoveries taper off rapidly over the first ~15 buckets and drop near zero thereafter, confirming a stable core enterprise communication topology punctuated by localized attack bursts.

## Key Features

* **Streaming Sliding-Window Tracker:** Tracks live active subgraphs and rolling attack ratios without rebuilding the entire graph per event.
* **Time-Bucket Snapshot Reporting:** Identifies peak anomaly windows and first-seen edge discovery rates.
* **Text Reports & PNG Visualization:** Exports `temporal_snapshots.txt` and `temporal_active_edges.png`.

## Project Structure

```text
gds_temporal/
├── Cargo.toml                  # Package manifest and dependencies
├── README.md                   # Module documentation
├── src/
│   ├── lib.rs                  # Stream analyzer, sliding window state, temporal graph builder, report & PNG exporters
│   └── main.rs                 # CLI entry point analyzing the enterprise network traffic stream
└── tests/
    └── temporal_tests.rs       # Integration tests for bucket snapshots, peak attack detection, cumulative filtering, and config validation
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

* `temporal_snapshots.txt`
* `temporal_active_edges.png`

## Library API Usage

```rust
use gds_temporal::{
    TemporalConfig, active_edges_after_event, analyze_temporal_stream, build_temporal_graph,
    load_traffic_rows, render_temporal_report,
};

fn run_temporal() -> anyhow::Result<()> {
    let rows = load_traffic_rows("./data/enterprise_network_traffic_dirty_test.csv")?;
    let cfg = TemporalConfig {
        sliding_window_events: 200,
        bucket_size: 250,
    };

    let report = analyze_temporal_stream(&rows, &cfg)?;
    println!("{}", render_temporal_report(&report));

    let graph = build_temporal_graph(&rows);
    println!("Edges active by event 50000: {}", active_edges_after_event(&graph, 50_000));
    Ok(())
}
```

## Author

Radim Közl