use rusqlite::Connection;
use sqlite_connection_server::{load_database_schema, open_sqlite_connection, SqliteStore};
use tempfile::TempDir;

#[tokio::test]
async fn test_load_schema_with_pk_fk_and_indexes() {
    let temp = TempDir::new().unwrap();
    let db_path = temp.path().join("test.sqlite");

    {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             CREATE TABLE teams (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE);
             CREATE TABLE drivers (
                 id INTEGER PRIMARY KEY,
                 team_id INTEGER NOT NULL REFERENCES teams(id),
                 name TEXT NOT NULL
             );
             CREATE INDEX idx_drivers_team ON drivers(team_id);
             INSERT INTO teams (id, name) VALUES (1, 'McLaren');
             INSERT INTO drivers (id, team_id, name) VALUES (10, 1, 'Lando Norris');",
        )
        .unwrap();
    }

    let store = SqliteStore::new(&db_path, true).unwrap();
    let schema = store.get_schema().await.unwrap();

    assert_eq!(schema.table_count, 2);
    assert!(schema.read_only);
    assert!(schema.foreign_keys_enabled);

    let drivers = schema.tables.iter().find(|t| t.name == "drivers").unwrap();
    assert_eq!(drivers.row_count, 1);
    assert_eq!(drivers.foreign_keys.len(), 1);
    assert_eq!(drivers.foreign_keys[0].to_table, "teams");
    assert_eq!(drivers.indexes.len(), 1);

    let ro_conn = open_sqlite_connection(&db_path, true).unwrap();
    let loaded = load_database_schema(&ro_conn, &db_path, true).unwrap();
    assert_eq!(loaded.table_count, 2);
}