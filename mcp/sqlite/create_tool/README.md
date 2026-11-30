# SQLite Query Tool Server and Client (`create_tool`)

A Rust (Edition 2024) client–server tutorial demonstrating safe read-only and opt-in write SQL tool execution (`read_query` and `write_query`) over a SQLite database (using the 14-table Formula 1 dataset) with `tokio`, `rusqlite`, `axum`, and `reqwest`.

## Overview

The `create_tool` tutorial is split into two crates that communicate over HTTP/JSON:

* **`create_tool_server`**: Opens a SQLite database in read-only mode by default (`SQLITE_OPEN_READ_ONLY`, `PRAGMA query_only = ON`, `PRAGMA foreign_keys = ON`), validates incoming SQL statements (stripping line/block comments, blocking multi-statement batches, and enforcing keyword rules), and executes bounded queries off the async executor via `tokio::task::spawn_blocking`.
* **`create_tool_client`**: Connects to the running tool server via `reqwest`, lists available tools (`read_query`, `write_query`), runs typed analytical queries, and invokes tools dynamically through the unified `/tools/call` endpoint.

### Project Structure

```text
sqlite/
└── create_tool/
    ├── README.md
    ├── create_tool_server/
    │   ├── Cargo.toml
    │   ├── source/
    │   │   └── formula1_worl_championship.sqlite
    │   ├── src/
    │   │   ├── lib.rs                 # SQL validation, read/write tool execution & axum router
    │   │   └── main.rs                # CLI server entrypoint (default 127.0.0.1:3004, read-only)
    │   └── tests/
    │       └── tool_tests.rs          # SQL guardrails, row-limit & write-flag unit tests
    └── create_tool_client/
        ├── Cargo.toml
        ├── src/
        │   ├── lib.rs                 # Typed HTTP tool client (SqliteToolsClient)
        │   └── main.rs                # CLI client listing tools and running F1 queries
        └── tests/
            └── client_tests.rs        # Client unit tests
```

## Available Tools

* **`read_query`** (*non-mutating*, always enabled): Executes a single validated `SELECT` or `WITH` query. Wraps the query with `LIMIT (max_rows + 1)` (default `100`, capped at `1000`) to prevent unbounded scans on large tables such as `lap_times` (`589,081` rows) and reports `truncated` and `duration_ms`.
* **`write_query`** (*mutating*, disabled by default): Executes a single `INSERT`, `UPDATE`, or `DELETE` statement only when the server is explicitly started with `--allow-write` or `ALLOW_WRITE=true`. DDL and `PRAGMA` statements remain blocked.

## HTTP Endpoints

| Method | Path | Description |
| :--- | :--- | :--- |
| `GET` | `/tools` | Lists available tools, mutating flags, and whether `write_query` is currently enabled. |
| `POST` | `/tools/call` | Unified MCP-style tool invocation endpoint accepting `{"name": "...", "arguments": {...}}`. |
| `POST` | `/tools/read_query` | Direct endpoint for `read_query` accepting `{"sql": "...", "max_rows": 100}`. |
| `POST` | `/tools/write_query` | Direct endpoint for `write_query` accepting `{"sql": "..."}` (requires `--allow-write`). |

## Prerequisites

* **Rust Toolchain:** Rust 1.85+ (Edition 2024) with `cargo`
* **SQLite Database:** A populated SQLite database file (such as `formula1_worl_championship.sqlite` placed in `create_tool_server/source/`)

## Usage

### 1. Start the Tool Server

From `sqlite/create_tool/create_tool_server` (safe read-only mode by default):

```bash
cargo run
```

Optional CLI arguments and write-mode flag:

```bash
cargo run -- <db_path> <bind_addr> --allow-write
```

### 2. Run the Tool Client

In a second terminal, from `sqlite/create_tool/create_tool_client`:

```bash
cargo run
```

Optional server URL argument:

```bash
cargo run -- http://127.0.0.1:3004
```

Example output:

```text
Available tools at http://127.0.0.1:3004:
  - read_query (mutating=false, write_enabled=true): Execute a safe read-only SQLite SELECT or WITH query with row limits.
  - write_query (mutating=true, write_enabled=false): Execute an INSERT, UPDATE, or DELETE statement when write mode is enabled.

=== Top 5 F1 Drivers by Points (21 ms) ===
[
  {
    "forename": "Lewis",
    "surname": "Hamilton",
    "total_points": 4820.5
  },
  {
    "forename": "Sebastian",
    "surname": "Vettel",
    "total_points": 3098.0
  }
]

=== Generic call_tool('read_query') ===
{
  "tool": "read_query",
  "is_error": false,
  "result": {
    "columns": [
      "year",
      "races_count"
    ],
    "duration_ms": 0,
    "row_count": 3,
    "rows": [
      {
        "races_count": 24,
        "year": 2024
      }
    ],
    "truncated": false
  }
}
```

## Running Tests

Run unit and integration tests inside each crate:

```bash
# In create_tool_server
cargo test

# In create_tool_client
cargo test
```

## Next Steps

Combine `prompts`, `resources`, and `tools` into a single unified Model Context Protocol (`rmcp`) server exposing full SQLite introspection and query capabilities over standard MCP transports.

## License

MIT