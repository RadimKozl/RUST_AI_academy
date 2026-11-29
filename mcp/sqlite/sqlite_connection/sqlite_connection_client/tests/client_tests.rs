use sqlite_connection_client::SqliteConnectionClient;

#[test]
fn test_client_base_url_normalization() {
    let c = SqliteConnectionClient::new("http://127.0.0.1:3001/");
    assert_eq!(c.base_url(), "http://127.0.0.1:3001");
}