# Universal Config-Driven SQLite MCP Server and Client (`universal_mcp`)

A unified, configuration-driven Rust (Edition 2024) Model Context Protocol (MCP) style client–server tutorial for SQLite databases (demonstrated on the 14-table Formula 1 World Championship dataset) built with `tokio`, `rusqlite`, `axum`, `reqwest`, and `serde`.

## Overview

The `universal_mcp` project consolidates all core MCP capabilities—**database schema introspection**, **resources**, **prompts**, and **safe/paginated tools**—into a single configurable server driven by `config.json`:

* **`universal_mcp_server`** (or `sqlite_connection_server`): Loads runtime settings, row/pagination limits, domain instructions, and custom prompt templates from `config.json`. Automatically introspects the connected SQLite database (`sqlite_master`, `PRAGMA table_info`, `PRAGMA foreign_key_list`) and serves all endpoints asynchronously via `axum` and `tokio::task::spawn_blocking`.
* **`universal_mcp_client`** (or `sqlite_connection_client`): Connects to the server over HTTP/JSON, inspects server metadata and resources, renders built-in and custom prompts, and runs bounded and paginated analytical SQL queries.

### Project Structure

```text
sqlite/
└── universal_mcp/
    ├── README.md
    ├── universal_mcp_server/
    │   ├── Cargo.toml
    │   ├── config.json                # Server, database, limits & custom prompt configuration
    │   ├── source/
    │   │   └── formula1_worl_championship.sqlite
    │   ├── src/
    │   │   ├── lib.rs                 # Config loader, introspection, resources, prompts, tools & router
    │   │   └── main.rs                # CLI server entrypoint (loads config.json, default 127.0.0.1:3006)
    │   └── tests/
    │       └── universal_tests.rs     # End-to-end store & guardrail tests
    └── universal_mcp_client/
        ├── Cargo.toml
        ├── src/
        │   ├── lib.rs                 # Typed HTTP client for all Universal MCP endpoints
        │   └── main.rs                # CLI client demonstrating resources, prompts & tools
        └── tests/
            └── client_tests.rs        # Client unit tests
```

## Configuration (`config.json`)

Place `config.json` in the server working directory (or pass a custom path as the first CLI argument):

```json
{
  "server_name": "universal-sqlite-mcp-server",
  "server_version": "0.1.0",
  "bind_addr": "127.0.0.1:3006",
  "db_path": ".\\source\\formula1_worl_championship.sqlite",
  "allow_write": false,
  "default_max_rows": 100,
  "hard_max_rows": 1000,
  "default_page_size": 25,
  "max_page_size": 500,
  "sample_rows_limit": 5,
  "domain_instructions": "You are querying the Formula 1 World Championship SQLite database. Always inspect schema and foreign keys first, use explicit JOINs on *_id columns, and use paginated_query for large tables such as lap_times or results.",
  "custom_prompts": [
    {
      "name": "f1_driver_standings",
      "description": "Generate a SQL query to rank Formula 1 drivers by championship points or wins.",
      "arguments": ["season_year"],
      "template": "Write a read-only SQLite query against the F1 database to rank drivers by total points and race wins for season {{season_year}}. Join results, races, and drivers."
    }
  ]
}
```

## Capabilities & HTTP Endpoints

### 1. Server Info & Database Model
| Method | Path | Description |
| :--- | :--- | :--- |
| `GET` | `/info` | Returns server name, version, database path, `allow_write` status, table count, and capabilities. |
| `GET` | `/schema` | Introspects all user tables, columns, primary keys, foreign keys, and row counts. |

### 2. Resources
| Method | Path | Description |
| :--- | :--- | :--- |
| `GET` | `/resources` | Lists `sqlite://schema`, `sqlite://tables`, and per-table `schema` and `sample` URIs. |
| `POST` | `/resources/read` | Reads a resource by URI (e.g., `{"uri": "sqlite://table/drivers/sample"}`). |

### 3. Prompts
| Method | Path | Description |
| :--- | :--- | :--- |
| `GET` | `/prompts` | Lists built-in prompts (`explore_database`, `write_sql_query`, `analyze_table`, `paginate_large_table`) plus `custom_prompts` from `config.json`. |
| `POST` | `/prompts/get` | Renders a prompt with live schema context and argument substitution (`{"name": "...", "arguments": {...}}`). |

### 4. Tools
| Method | Path | Description |
| :--- | :--- | :--- |
| `GET` | `/tools` | Lists available tools (`read_query`, `paginated_query`, `write_query`) and their enabled state. |
| `POST` | `/tools/read_query` | Executes a validated read-only `SELECT` or `WITH` query bounded by `max_rows`. |
| `POST` | `/tools/paginated_query` | Executes a read-only query with `page` and `page_size` pagination (`LIMIT + 1` lookahead, `has_more`, `next_page`). |
| `POST` | `/tools/write_query` | Executes a single `INSERT`, `UPDATE`, or `DELETE` statement when `allow_write: true` (or `--allow-write`). |
| `POST` | `/tools/call` | Unified MCP-style tool dispatch endpoint accepting `{"name": "...", "arguments": {...}}`. |

## Prerequisites

* **Rust Toolchain:** Rust 1.85+ (Edition 2024) with `cargo`
* **SQLite Database:** A populated SQLite database file (such as `formula1_worl_championship.sqlite` in `source/`)

## Usage

### 1. Start the Universal MCP Server

From `sqlite/universal_mcp/universal_mcp_server`:

```bash
cargo run
```

Optional custom config path and write-mode override:

```bash
cargo run -- path/to/config.json --allow-write
```

### 2. Run the Universal MCP Client

In a second terminal, from `sqlite/universal_mcp/universal_mcp_client`:

```bash
cargo run
```

Optional server URL argument:

```bash
cargo run -- http://127.0.0.1:3006
```

## Running Tests

Run unit and integration tests in each crate:

```bash
# In universal_mcp_server
cargo test

# In universal_mcp_client
cargo test
```

## License

MIT