# SQLite Schema-Aware Prompt Server and Client (`create_prompt`)

A Rust (Edition 2024) client–server tutorial demonstrating dynamic, schema-aware prompt generation over a SQLite database (using the 14-table Formula 1 dataset) with `tokio`, `rusqlite`, `axum`, and `reqwest`.

## Overview

The `create_prompt` tutorial is split into two crates that communicate over HTTP/JSON:

* **`create_prompt_server`**: Connects to a SQLite database in read-only mode (`SQLITE_OPEN_READ_ONLY`, `PRAGMA query_only = ON`, `PRAGMA foreign_keys = ON`), introspects live table, column, primary key, and foreign key metadata, and dynamically renders structured AI prompts (`system_instructions`, `analyze_database_schema`, etc.) via `axum`.
* **`create_prompt_client`**: Connects to the running prompt server via `reqwest`, lists available prompts, and fetches rendered prompt payloads with optional arguments (such as `focus_table=lap_times`).

### Project Structure

```text
sqlite/
├── database/
│   └── data/
│       └── formula1_worl_championship.sqlite
└── create_prompt/
    ├── README.md
    ├── create_prompt_server/
    │   ├── Cargo.toml
    │   ├── src/
    │   │   ├── lib.rs                 # Read-only SQLite store, schema summary, prompt rendering & axum router
    │   │   └── main.rs                # CLI server entrypoint (default 127.0.0.1:3002)
    │   └── tests/
    │       └── prompt_tests.rs        # Unit and schema-prompt rendering tests
    └── create_prompt_client/
        ├── Cargo.toml
        ├── src/
        │   ├── lib.rs                 # Typed HTTP prompt client (SqlitePromptsClient)
        │   └── main.rs                # CLI client listing and rendering prompts
        └── tests/
            └── client_tests.rs        # Client unit tests
```

## Available Prompts

* **`system_instructions`**: Provides core safety and analytical rules for an assistant querying the SQLite database in read-only mode (explicit `JOIN`s via foreign keys, schema adherence, and `LIMIT` usage on large tables).
* **`analyze_database_schema`** (optional argument: `focus_table`): Dynamically injects all 14 database tables, column types, primary keys (including composite PKs), and foreign key relationships into an analytical prompt, highlighting a specific table when `focus_table` is supplied.

## HTTP Endpoints

| Method | Path | Description |
| :--- | :--- | :--- |
| `GET` | `/prompts` | Lists all available prompt descriptors and their supported arguments. |
| `GET` | `/prompts/{name}` | Renders a prompt by name, accepting optional query parameters (e.g., `?focus_table=lap_times`). |
| `POST` | `/prompts/render` | Renders a prompt from a JSON body (`{"name": "...", "arguments": {...}}`). |

## Prerequisites

* **Rust Toolchain:** Rust 1.85+ (Edition 2024) with `cargo`
* **SQLite Database:** A populated SQLite database file (such as the 14-table Formula 1 dataset)

## Usage

### 1. Start the Prompt Server

From `sqlite/create_prompt/create_prompt_server`:

```bash
cargo run
```

Optional CLI arguments:

```bash
cargo run -- <db_path> <bind_addr>
```

### 2. Run the Prompt Client

In a second terminal, from `sqlite/create_prompt/create_prompt_client`:

```bash
cargo run
```

Optional server URL argument:

```bash
cargo run -- http://127.0.0.1:3002
```

Example output:

```text
Available prompts at http://127.0.0.1:3002:
- system_instructions (): Rules for an assistant querying the database
- analyze_database_schema (focus_table): Schema overview with an optional table to focus on

=== system_instructions ===
You are a data analyst working with the SQLite database 'formula1_worl_championship.sqlite' (14 tables).
- Write only read-only SELECT queries.
- Use only tables and columns that exist in the schema.
- Join tables through their foreign keys.
- Add LIMIT when a result could be large.
- If the data cannot answer a question, say so.

=== analyze_database_schema (focus=lap_times) ===
Analyze the schema of the SQLite database 'formula1_worl_championship.sqlite' (14 tables)...
```

## Running Tests

Run unit and integration tests inside each crate:

```bash
# In create_prompt_server
cargo test

# In create_prompt_client
cargo test
```

## Next Steps

The next stage of the tutorial adds database resources (`table://{name}/schema`, `table://{name}/sample`), safe read-only/read-write SQL query execution (`read_query` and `write_query`), and full Model Context Protocol (`rmcp`) transport integration.

## License

MIT