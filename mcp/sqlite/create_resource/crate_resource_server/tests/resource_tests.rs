use crate_resource_server::{
    available_resources, open_sqlite_readonly, read_resource_by_uri,
};
use rusqlite::Connection;
use tempfile::TempDir;

#[test]
fn test_read_table_schema_and_sample_resources() {
    let temp = TempDir::new().unwrap();
    let db_path = temp.path().join("f1_res.sqlite");

    {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             CREATE TABLE circuits (
                 circuit_id INTEGER PRIMARY KEY,
                 name TEXT NOT NULL,
                 country TEXT NOT NULL
             );
             INSERT INTO circuits VALUES (1, 'Monza', 'Italy');
             INSERT INTO circuits VALUES (2, 'Spa-Francorchamps', 'Belgium');",
        )
        .unwrap();
    }

    let conn = open_sqlite_readonly(&db_path).unwrap();
    assert_eq!(available_resources().len(), 4);

    let schema_res = read_resource_by_uri(&conn, &db_path, "sqlite://tables/circuits/schema").unwrap();
    assert_eq!(schema_res.contents["name"], "circuits");
    assert_eq!(schema_res.contents["row_count"], 2);

    let sample_res =
        read_resource_by_uri(&conn, &db_path, "sqlite://tables/circuits/sample?limit=1").unwrap();
    assert_eq!(sample_res.contents["row_count"], 1);
    assert_eq!(sample_res.contents["rows"][0]["name"], "Monza");
}