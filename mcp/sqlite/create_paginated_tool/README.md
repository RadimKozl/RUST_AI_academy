# SQLite Paginated Query Tool Server and Client (`create_paginated_tool`)

A Rust (Edition 2024) client–server tutorial demonstrating bounded, page-based SQLite query execution (`paginated_query`) over large tables (such as `lap_times` with `589,081` rows in the Formula 1 dataset) using `tokio`, `rusqlite`, `axum`, and `reqwest`.

## Overview

The `create_paginated_tool` tutorial is split into two crates that communicate over HTTP/JSON:

* **`create_paginated_tool_server`**: Opens a SQLite database in strict read-only mode (`SQLITE_OPEN_READ_ONLY`, `PRAGMA query_only = ON`, `PRAGMA foreign_keys = ON`), validates incoming `SELECT` or `WITH` queries, wraps them with `LIMIT (page_size + 1) OFFSET ((page - 1) * page_size)` to detect `has_more` without an expensive full-table `COUNT(*)`, and runs blocking SQLite calls via `tokio::task::spawn_blocking`.
* **`create_paginated_tool_client`**: Connects to the running server via `reqwest`, inspects available tool metadata, and iterates sequentially across pages using `next_page`.

### Project Structure

```text
sqlite/
└── create_paginated_tool/
    ├── README.md
    ├── create_paginated_tool_server/
    │   ├── Cargo.toml
    │   ├── source/
    │   │   └── formula1_worl_championship.sqlite
    │   ├── src/
    │   │   ├── lib.rs                 # SQL validation, LIMIT/OFFSET pagination & axum router
    │   │   └── main.rs                # CLI server entrypoint (default 127.0.0.1:3005)
    │   └── tests/
    │       └── paginated_tests.rs     # Pagination & read-only guardrail unit tests
    └── create_paginated_tool_client/
        ├── Cargo.toml
        ├── src/
        │   ├── lib.rs                 # Typed HTTP paginated tool client (SqlitePaginatedClient)
        │   └── main.rs                # CLI client iterating pages over lap_times
        └── tests/
            └── client_tests.rs        # Client unit tests
```

## Available Tools

* **`paginated_query`**: Executes a single validated read-only `SELECT` or `WITH` statement with `page` (1-based, default `1`) and `page_size` (default `25`, clamped to `1..=500`). Returns `columns`, `page`, `page_size`, `offset`, `row_count`, `has_more`, `next_page`, `duration_ms`, and `rows`.

## HTTP Endpoints

| Method | Path | Description |
| :--- | :--- | :--- |
| `GET` | `/tools` | Lists the `paginated_query` tool descriptor along with `default_page_size` and `max_page_size`. |
| `POST` | `/tools/paginated_query` | Executes a paginated read-only query accepting `{"sql": "...", "page": 1, "page_size": 25}`. |
| `POST` | `/tools/call` | Unified MCP-style tool invocation endpoint accepting `{"name": "paginated_query", "arguments": {...}}`. |

## Prerequisites

* **Rust Toolchain:** Rust 1.85+ (Edition 2024) with `cargo`
* **SQLite Database:** A populated SQLite database file (such as `formula1_worl_championship.sqlite` placed in `create_paginated_tool_server/source/`)

## Usage

### 1. Start the Paginated Tool Server

From `sqlite/create_paginated_tool/create_paginated_tool_server`:

```bash
cargo run
```

Optional CLI arguments:

```bash
cargo run -- <db_path> <bind_addr>
```

### 2. Run the Paginated Tool Client

In a second terminal, from `sqlite/create_paginated_tool/create_paginated_tool_client`:

```bash
cargo run
```

Optional server URL argument:

```bash
cargo run -- http://127.0.0.1:3005
```

Example output:

```text
Available paginated tools at http://127.0.0.1:3005:
  - paginated_query (default_page_size=25, max_page_size=500): Execute a read-only SQLite SELECT or WITH query with page/page_size pagination.

=== Page 1 (offset=0, rows=5, has_more=true, 209 ms) ===
[
  {
    "driver_id": 846,
    "lap": 1,
    "position": 1,
    "race_id": 1144,
    "time": "1:31.142"
  }
]

=== Page 2 (offset=5, rows=5, has_more=true, 69 ms) ===
[
  {
    "driver_id": 4,
    "lap": 1,
    "position": 6,
    "race_id": 1144,
    "time": "1:36.166"
  }
]
```

## Running Tests

Run unit and integration tests inside each crate:

```bash
# In create_paginated_tool_server
cargo test

# In create_paginated_tool_client
cargo test
```

## Next Steps

Combine `prompts`, `resources`, `tools`, and `paginated_query` into a single unified Model Context Protocol (`rmcp`) server exposing complete SQLite introspection and query capabilities over standard MCP transports.

## License

MIT