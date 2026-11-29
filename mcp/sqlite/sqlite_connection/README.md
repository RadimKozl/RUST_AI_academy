# SQLite Connection & Schema Introspection Server and Client (`sqlite_connection`)

A Rust (Edition 2024) client–server tutorial demonstrating safe SQLite connection management, read-only vs. read-write enforcement, database schema introspection (tables, columns, foreign keys, indexes, and row counts), and asynchronous execution with `tokio`, `rusqlite`, `axum`, and `reqwest`.

## Overview

The `sqlite_connection` workspace is split into two crates that communicate over HTTP/JSON:

* **`sqlite_connection_server`**: Opens a SQLite database (defaulting to read-only mode with `PRAGMA query_only = ON` and `PRAGMA foreign_keys = ON`), runs blocking `rusqlite` schema queries inside `tokio::task::spawn_blocking`, and exposes `/health`, `/schema`, and `/tables/{name}` via `axum`.
* **`sqlite_connection_client`**: Connects to the running server via `reqwest`, verifies health status, and fetches full database or per-table schema metadata.

### Project Structure

```text
sqlite/
├── database/
│   └── data/
│       └── formula1_worl_ championship.sqlite
└── sqlite_connection/
    ├── README.md
    ├── sqlite_connection_server/
    │   ├── Cargo.toml
    │   ├── src/
    │   │   ├── lib.rs                 # Connection setup, schema loader, SqliteStore & axum router
    │   │   └── main.rs                # CLI server entrypoint (default 127.0.0.1:3001)
    │   └── tests/
    │       └── schema_tests.rs        # Schema introspection & FK/index tests
    └── sqlite_connection_client/
        ├── Cargo.toml
        ├── src/
        │   ├── lib.rs                 # Typed HTTP client (SqliteConnectionClient)
        │   └── main.rs                # CLI client printing table counts and FK metadata
        └── tests/
            └── client_tests.rs        # Client unit tests
```

## Key Features

* **Read-Only Protection:** Opens connections with `SQLITE_OPEN_READ_ONLY` and enables `PRAGMA query_only = ON` when `read_only = true`, or enables `WAL` mode and `PRAGMA foreign_keys = ON` in read-write mode.
* **Complete Schema Introspection (`DatabaseSchema`):**
  * Discovers user tables from `sqlite_master` (excluding internal `sqlite_%` tables).
  * Collects column metadata (`cid`, `name`, `type`, `not_null`, `default_value`, `primary_key_order`) via `PRAGMA table_info`.
  * Collects foreign key relationships (`id`, `seq`, `from_column`, `to_table`, `to_column`, `on_update`, `on_delete`) via `PRAGMA foreign_key_list`.
  * Collects index metadata (`seq`, `name`, `unique`, `origin`, `partial`) via `PRAGMA index_list` and row counts via `SELECT COUNT(*)`.
* **Non-Blocking Async Integration:** Wraps synchronous `rusqlite` calls behind `Arc<Mutex<Connection>>` and `tokio::task::spawn_blocking` so async HTTP handlers remain responsive.

## HTTP Endpoints

| Method | Path | Description |
| :--- | :--- | :--- |
| `GET` | `/health` | Returns server status, `read_only` flag, and total `table_count`. |
| `GET` | `/schema` | Returns the full `DatabaseSchema` JSON payload across all user tables. |
| `GET` | `/tables/{name}` | Returns `TableSchema` details for a single table (`404 Not Found` if missing). |

## Prerequisites

* **Rust Toolchain:** Rust 1.85+ (Edition 2024) with `cargo`
* **SQLite Database:** A populated SQLite database file (such as the 14-table Formula 1 dataset)

## Usage

### 1. Start the Server

From `sqlite/sqlite_connection/sqlite_connection_server`:

```powershell
cargo run
```

Optional CLI arguments:

```powershell
cargo run -- <db_path> <mode:ro|rw> <bind_addr>
```

### 2. Run the Client

In a second terminal, from `sqlite/sqlite_connection/sqlite_connection_client`:

```powershell
cargo run
```

Example output:

```text
Connected to http://127.0.0.1:3001 (status=ok, read_only=true, tables=14)
- circuits                 rows=     77 cols= 9 fks=0
- constructor_results      rows=  12625 cols= 5 fks=2
- constructor_standings    rows=  13391 cols= 7 fks=2
- constructors             rows=    212 cols= 5 fks=0
- driver_standings         rows=  34863 cols= 7 fks=2
- drivers                  rows=    861 cols= 9 fks=0
- lap_times                rows= 589081 cols= 6 fks=2
- pit_stops                rows=  11371 cols= 7 fks=2
- qualifying               rows=  10494 cols= 9 fks=3
- races                    rows=   1125 cols=18 fks=2
- results                  rows=  26759 cols=18 fks=4
- seasons                  rows=     75 cols= 2 fks=0
- sprint_results           rows=    360 cols=16 fks=4
- status                   rows=    139 cols= 2 fks=0
```

## Running Tests

Run unit and integration tests inside each crate:

```powershell
# In sqlite_connection_server
cargo test

# In sqlite_connection_client
cargo test
```

## Next Steps

The next stage of the tutorial adds parameterized query execution (`read_query` and `write_query` with `read_only` enforcement and JSON row serialization) before transitioning to full Model Context Protocol (MCP) support.

## License

MIT