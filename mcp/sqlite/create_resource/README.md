# SQLite Schema-Aware Resource Server and Client (`create_resource`)

A Rust (Edition 2024) client–server tutorial demonstrating schema introspection, table metadata, and bounded sample-row resources over a SQLite database (using the 14-table Formula 1 dataset) with `tokio`, `rusqlite`, `axum`, and `reqwest`.

## Overview

The `create_resource` tutorial is split into two crates that communicate over HTTP/JSON:

* **`crate_resource_server`**: Opens a SQLite database in read-only mode (`SQLITE_OPEN_READ_ONLY`, `PRAGMA query_only = ON`, `PRAGMA foreign_keys = ON`) and exposes static and URI-templated resources (`sqlite://schema`, `sqlite://tables`, `sqlite://tables/{name}/schema`, `sqlite://tables/{name}/sample`) via `axum`.

* **`create_resource_client`**: Connects to the running resource server via `reqwest`, lists available static and template resources, and fetches structured JSON payloads for database overviews, table schemas, and clamped sample rows.

### Project Structure

```
sqlite/
├── database/
│   └── data/
│       └── formula1_worl_championship.sqlite
└── create_resource/
    ├── README.md
    ├── crate_resource_server/
    │   ├── Cargo.toml
    │   ├── src/
    │   │   ├── lib.rs                 # Read-only SQLite store, schema & sample loaders, axum router
    │   │   └── main.rs                # CLI server entrypoint (default 127.0.0.1:3003)
    │   └── tests/
    │       └── resource_tests.rs      # Unit and resource-reading tests
    └── create_resource_client/
        ├── Cargo.toml
        ├── src/
        │   ├── lib.rs                 # Typed HTTP resource client (SqliteResourcesClient)
        │   └── main.rs                # CLI client listing and reading resources
        └── tests/
            └── client_tests.rs        # Client unit tests

```

## Available Resources

* **`sqlite://schema`** (*static*, `application/json`): Full database schema across all 14 tables, including column definitions, primary keys, foreign key relationships, and row counts.

* **`sqlite://tables`** (*static*, `application/json`): Summary list of all SQLite tables with `row_count`, `column_count`, and `foreign_key_count`.

* **`sqlite://tables/{name}/schema`** (*template*, `application/json`): Schema metadata and foreign keys for a single table (for example, `sqlite://tables/results/schema`).

* **`sqlite://tables/{name}/sample`** (*template*, `application/json`): Sample rows from a validated table name with an optional `limit` query parameter (clamped to `1..=50`, defaulting to `5`), for example `sqlite://tables/circuits/sample?limit=3`.

## HTTP Endpoints

| Method | Path | Description |
| ----- | ----- | ----- |
| `GET` | `/resources` | Lists all available static and template resource descriptors. |
| `GET` | `/resources/read?uri=...` | Reads a resource by URI (`sqlite://schema`, `sqlite://tables`, `sqlite://tables/{name}/schema`, or `sqlite://tables/{name}/sample?limit=...`). |
| `GET` | `/resources/schema` | Shortcut endpoint returning the full database schema resource. |
| `GET` | `/resources/tables` | Shortcut endpoint returning the tables overview resource. |
| `GET` | `/resources/tables/{name}/schema` | Shortcut endpoint returning schema metadata for table `{name}`. |
| `GET` | `/resources/tables/{name}/sample` | Shortcut endpoint returning sample rows for table `{name}` with optional `?limit=...`. |

## Prerequisites

* **Rust Toolchain:** Rust 1.85+ (Edition 2024) with `cargo`

* **SQLite Database:** A populated SQLite database file (such as the 14-table Formula 1 dataset)

## Usage

### 1. Start the Resource Server

From `sqlite/create_resource/crate_resource_server`:

```
cargo run

```

Optional CLI arguments:

```
cargo run -- <db_path> <bind_addr>

```

### 2. Run the Resource Client

In a second terminal, from `sqlite/create_resource/create_resource_client`:

```
cargo run

```

Optional server URL argument:

```
cargo run -- http://127.0.0.1:3003

```

Example output:

```
Available resources at http://127.0.0.1:3003:
  - sqlite://schema [static] (application/json): Full schema across all tables including columns, primary keys, foreign keys, and row counts.
  - sqlite://tables [static] (application/json): List of all SQLite tables with row counts and foreign key counts.
  - sqlite://tables/{name}/schema [template] (application/json): Schema metadata for a single table (e.g. sqlite://tables/results/schema).
  - sqlite://tables/{name}/sample [template] (application/json): Sample rows for a table (e.g. sqlite://tables/lap_times/sample?limit=5).

=== sqlite://tables ===
[
  {
    "column_count": 9,
    "foreign_key_count": 0,
    "name": "circuits",
    "row_count": 77
  }
]

=== sqlite://tables/circuits/sample?limit=3 ===
{
  "limit": 3,
  "row_count": 3,
  "rows": [
    {
      "alt": 10,
      "circuit_id": 1,
      "circuit_ref": "albert_park",
      "country": "Australia",
      "lat": -37.8497,
      "lng": 144.968,
      "location": "Melbourne",
      "name": "Albert Park Grand Prix Circuit",
      "url": "http://en.wikipedia.org/wiki/Melbourne_Grand_Prix_Circuit"
    }
  ],
  "table": "circuits"
}

```

## Running Tests

Run unit and integration tests inside each crate:

```
# In crate_resource_server
cargo test

# In create_resource_client
cargo test

```

## Next Steps

Continue to safe read-only and read-write SQL query execution tools (`read_query` and `write_query`) and unified Model Context Protocol (`rmcp`) transport integration combining prompts, resources, and tools.

## License

MIT