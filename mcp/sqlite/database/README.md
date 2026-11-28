# Formula 1 Relational SQLite Database & Rust CSV Importer (`import_data`)

A fast, transactional CSV-to-SQLite ETL pipeline written in Rust (Edition 2024) that builds a normalized, 14-table relational Formula 1 database from Kaggle CSV datasets with enforced primary keys, foreign key constraints, and query-optimized indexes.

## Overview

The `import_data` crate reads raw Formula 1 CSV files, normalizes missing values (`\N` to SQL `NULL`), validates numeric types, and ingests all records within a single atomic SQLite transaction. After committing, it runs `PRAGMA foreign_key_check` to guarantee zero orphaned references across the entire dataset.

### Project Structure

```text
sqlite/database/
├── data/
│   ├── *.csv                                 # Raw Kaggle F1 CSV files
│   └── formula1_worl_ championship.sqlite    # Generated SQLite database
└── import_data/
    ├── Cargo.toml
    ├── README.md
    ├── schema.sql                            # Relational DDL (14 tables, PKs, FKs, indexes)
    ├── src/
    │   ├── lib.rs                            # Transactional CSV parser, DB initializer & FK validator
    │   └── main.rs                           # CLI runner
    └── tests/
        └── import_tests.rs                   # Automated integration tests using tempfile
```

## Database Schema (14 Tables)

Foreign keys are enabled (`PRAGMA foreign_keys = ON`) and tables are loaded in topological dependency order:

### Reference / Dimension Tables
1. **`seasons`** (`year` PK) — 75 seasons (1950–2024).
2. **`circuits`** (`circuit_id` PK, `circuit_ref` UNIQUE) — 77 racing circuits with geographic coordinates (`lat`, `lng`, `alt`).
3. **`races`** (`race_id` PK, FK $\rightarrow$ `seasons.year`, `circuits.circuit_id`) — 1,125 Grands Prix including practice, qualifying, and sprint schedules.
4. **`constructors`** (`constructor_id` PK, `constructor_ref` UNIQUE) — 212 F1 constructors/teams.
5. **`drivers`** (`driver_id` PK, `driver_ref` UNIQUE) — 861 drivers with racing numbers, three-letter codes, and biographical data.
6. **`status`** (`status_id` PK, `status` UNIQUE) — 139 race classification/retirement statuses.

### Fact & Telemetry Tables
7. **`results`** (`result_id` PK, FKs $\rightarrow$ `races`, `drivers`, `constructors`, `status`) — 26,759 Grand Prix race results.
8. **`sprint_results`** (`result_id` PK, FKs $\rightarrow$ `races`, `drivers`, `constructors`, `status`) — 360 Sprint race results.
9. **`constructor_results`** (`constructor_results_id` PK, FKs $\rightarrow$ `races`, `constructors`) — 12,625 constructor points per race.
10. **`constructor_standings`** (`constructor_standings_id` PK, FKs $\rightarrow$ `races`, `constructors`) — 13,391 constructor championship standings after each round.
11. **`driver_standings`** (`driver_standings_id` PK, FKs $\rightarrow$ `races`, `drivers`) — 34,863 driver championship standings after each round.
12. **`qualifying`** (`qualify_id` PK, FKs $\rightarrow$ `races`, `drivers`, `constructors`) — 10,494 qualifying session results (`q1`, `q2`, `q3`).
13. **`pit_stops`** (Composite PK `(race_id, driver_id, stop)`, FKs $\rightarrow$ `races`, `drivers`) — 11,371 pit stop records.
14. **`lap_times`** (Composite PK `(race_id, driver_id, lap)`, FKs $\rightarrow$ `races`, `drivers`) — 589,081 lap-by-lap timing records.

## Key Features

* **Strict Type Normalization:** Converts Kaggle `\N` placeholders and empty strings into proper SQL `NULL` values while parsing integers (`i64`) and floating-point points/speeds (`f64`).
* **Composite Primary Keys:** Enforces uniqueness on `(race_id, driver_id, stop)` in `pit_stops` and `(race_id, driver_id, lap)` in `lap_times`.
* **Referential Integrity:** Enforces `ON DELETE RESTRICT ON UPDATE CASCADE` across all foreign keys and verifies integrity with `PRAGMA foreign_key_check`.
* **Performance Tuning:** Configures `PRAGMA journal_mode = WAL`, `PRAGMA synchronous = NORMAL`, and creates 20 indexes on foreign keys and common filter columns.
* **Self-Contained SQLite:** Uses `rusqlite` with the `bundled` feature, requiring no external SQLite installation on the host machine.

## Prerequisites

* **Rust Toolchain:** Rust 1.85+ (Edition 2024) with `cargo`
* **Dataset:** Formula 1 World Championship CSV files placed in `../data/` (or a custom directory)

## Usage

### Run the Importer

From the `sqlite/database/import_data` directory:

```powershell
# Use default paths (../data -> ../data/formula1_worl_ championship.sqlite)
cargo run

# Or specify custom CSV input directory and SQLite output file path
cargo run -- "C:\path\to\f1_csv" "..\data\f1.sqlite"
```

### Example Output

```text
2026-11-28T22:33:33.204004Z  INFO import_data: F1 CSV import completed and verified table_counts={"circuits": 77, "constructor_results": 12625, "constructor_standings": 13391, "constructors": 212, "driver_standings": 34863, "drivers": 861, "lap_times": 589081, "pit_stops": 11371, "qualifying": 10494, "races": 1125, "results": 26759, "seasons": 75, "sprint_results": 360, "status": 139}
Imported F1 CSVs into ../data/formula1_worl_ championship.sqlite
  circuits                 77
  constructor_results      12625
  constructor_standings    13391
  constructors             212
  driver_standings         34863
  drivers                  861
  lap_times                589081
  pit_stops                11371
  qualifying               10494
  races                    1125
  results                  26759
  seasons                  75
  sprint_results           360
  status                   139
```

## Running Tests

Run the automated integration test suite (creates a temporary SQLite database in `tempfile`, imports mock CSV records across all 14 tables, and verifies that foreign key violations are rejected):

```powershell
cargo test
```

## Next Steps

With the relational SQLite database built and verified, the next stage of the project exposes this database via an HTTP/SSE Model Context Protocol (MCP) server (`universal_mcp_sqlite`).

## License

MIT