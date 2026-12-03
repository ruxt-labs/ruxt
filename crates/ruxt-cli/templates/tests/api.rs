use ruxt::{
    TestClient,
    axum::{
        body::{Body, to_bytes},
        http::{Request, StatusCode, header},
        response::Response,
    },
};
use serde_json::{Value, json};

use {{crate_name}}::{MIGRATOR, app};

#[test]
fn startup_with_an_occupied_port_leaves_the_database_uncreated() {
    let working_directory = tempfile::tempdir().unwrap();
    let occupied = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_{{project_name}}"))
        .current_dir(working_directory.path())
        .env_remove("DATABASE_URL")
        .arg("--bind")
        .arg(occupied.local_addr().unwrap().to_string())
        .arg("serve")
        .output()
        .unwrap();

    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("binding HTTP server"));
    assert!(!working_directory.path().join("ruxt.db").exists());
}

#[test]
fn only_serve_requires_a_valid_bind_address() {
    let working_directory = tempfile::tempdir().unwrap();
    let database = working_directory.path().join("ruxt.db");
    let command = |subcommand: &str| {
        std::process::Command::new(env!("CARGO_BIN_EXE_{{project_name}}"))
            .current_dir(working_directory.path())
            .env_remove("DATABASE_URL")
            .env("BIND_ADDR", "not-a-socket-address")
            .arg(subcommand)
            .output()
            .unwrap()
    };

    let export = command("openapi");
    assert!(
        export.status.success(),
        "{}",
        String::from_utf8_lossy(&export.stderr)
    );
    let document: Value = serde_json::from_slice(&export.stdout).unwrap();
    assert!(document["paths"]["/notes"]["post"].is_object());
    assert!(!database.exists());

    let serve = command("serve");
    assert_eq!(serve.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&serve.stderr).contains("invalid HTTP bind address"));
    assert!(!database.exists());

    let migrate = command("migrate");
    assert!(
        migrate.status.success(),
        "{}",
        String::from_utf8_lossy(&migrate.stderr)
    );
    assert!(database.is_file());
}

#[tokio::test]
async fn rollback_uses_an_existing_database_and_a_nonnegative_version() {
    let working_directory = tempfile::tempdir().unwrap();
    let database = working_directory.path().join("rollback.db");
    let database_url = "sqlite://rollback.db";
    let command = |url: &str, arguments: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_{{project_name}}"))
            .current_dir(working_directory.path())
            .args(["--database-url", url])
            .args(arguments)
            .output()
            .unwrap()
    };

    let invalid_version = command(database_url, &["rollback", "-1"]);
    assert_eq!(invalid_version.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&invalid_version.stderr).contains("invalid value"));
    assert!(!database.exists());

    for url in [database_url, "sqlite://rollback.db?mode=rwc"] {
        let missing = command(url, &["rollback", "0"]);
        assert!(!missing.status.success());
        assert!(
            String::from_utf8_lossy(&missing.stderr).contains("opening existing SQLite database")
        );
        assert!(!database.exists());
    }

    let migrate = command(database_url, &["migrate"]);
    assert!(
        migrate.status.success(),
        "{}",
        String::from_utf8_lossy(&migrate.stderr)
    );
    assert!(database.is_file());
    let rollback = command(database_url, &["rollback", "0"]);
    assert!(
        rollback.status.success(),
        "{}",
        String::from_utf8_lossy(&rollback.stderr)
    );

    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .connect_with(
            sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&database)
                .read_only(true),
        )
        .await
        .unwrap();
    let history_rows: i64 = sqlx::query_scalar("SELECT count(*) FROM _sqlx_migrations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(history_rows, 0);
    pool.close().await;

    let memory = command("sqlite::memory:", &["rollback", "0"]);
    assert!(
        memory.status.success(),
        "{}",
        String::from_utf8_lossy(&memory.stderr)
    );
}

async fn test_app() -> TestClient {
    let database = ruxt_db::connect("sqlite::memory:").await.unwrap();
    ruxt_db::migrate(&database, &MIGRATOR).await.unwrap();
    TestClient::new(app(database))
}

async fn request(app: &TestClient, method: &str, path: &str, body: Option<&str>) -> Response {
    let mut request = Request::builder().method(method).uri(path);
    if body.is_some() {
        request = request.header(header::CONTENT_TYPE, "application/json");
    }
    app.send(
        request
            .body(Body::from(body.unwrap_or_default().to_owned()))
            .unwrap(),
    )
    .await
}

async fn read_json(response: Response) -> Value {
    let bytes = to_bytes(response.into_body(), 2 * 1024 * 1024)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

async fn problem(response: Response, expected_status: StatusCode) -> Value {
    assert_eq!(response.status(), expected_status);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "application/problem+json"
    );
    let body = read_json(response).await;
    assert_eq!(body["status"], expected_status.as_u16());
    assert!(body["title"].as_str().is_some());
    body
}

#[tokio::test]
async fn creates_lists_updates_and_deletes_notes() {
    let app = test_app().await;
    let draft = r#"{"title":"First note","body":"First version"}"#;
    let response = request(&app, "POST", "/notes", Some(draft)).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let note = read_json(response).await;
    let id = note["id"].as_i64().unwrap();
    let path = format!("/notes/{id}");

    let response = request(&app, "GET", &path, None).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(read_json(response).await, note);

    let updated = r#"{"title":"First note","body":"Second version"}"#;
    let response = request(&app, "PUT", &path, Some(updated)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(read_json(response).await["body"], "Second version");

    let second = r#"{"title":"Second note","body":""}"#;
    assert_eq!(
        request(&app, "POST", "/notes", Some(second)).await.status(),
        StatusCode::CREATED
    );
    let response = request(&app, "GET", "/notes?limit=1", None).await;
    let page = read_json(response).await;
    assert_eq!(page["next_after_id"], id);
    let response = request(&app, "GET", &format!("/notes?limit=1&after_id={id}"), None).await;
    let page = read_json(response).await;
    assert_eq!(page["items"][0]["title"], "Second note");
    assert!(page["next_after_id"].is_null());

    let response = request(&app, "DELETE", &path, None).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert!(to_bytes(response.into_body(), 1).await.unwrap().is_empty());
    problem(
        request(&app, "GET", &path, None).await,
        StatusCode::NOT_FOUND,
    )
    .await;
}

#[tokio::test]
async fn validation_and_business_errors_share_their_format() {
    let app = test_app().await;
    let draft = r#"{"title":"Unique","body":""}"#;
    assert_eq!(
        request(&app, "POST", "/notes", Some(draft)).await.status(),
        StatusCode::CREATED
    );
    problem(
        request(&app, "POST", "/notes", Some(draft)).await,
        StatusCode::CONFLICT,
    )
    .await;
    problem(
        request(&app, "POST", "/notes", Some("{")).await,
        StatusCode::BAD_REQUEST,
    )
    .await;
    problem(
        request(&app, "POST", "/notes", None).await,
        StatusCode::UNSUPPORTED_MEDIA_TYPE,
    )
    .await;

    let invalid = r#"{"title":"","body":""}"#;
    let error = problem(
        request(&app, "POST", "/notes", Some(invalid)).await,
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    assert!(
        error["errors"]
            .as_array()
            .is_some_and(|errors| !errors.is_empty())
    );
    problem(
        request(&app, "GET", "/missing", None).await,
        StatusCode::NOT_FOUND,
    )
    .await;
}

#[tokio::test]
async fn openapi_describes_the_live_routes() {
    let app = test_app().await;
    let spec = read_json(request(&app, "GET", "/openapi.json", None).await).await;
    let create = &spec["paths"]["/notes"]["post"];
    assert_eq!(create["operationId"], "create_note");
    assert_eq!(create["requestBody"]["required"], true);
    assert!(create["responses"]["201"]["content"]["application/json"].is_object());
    assert!(create["responses"]["422"]["content"]["application/problem+json"].is_object());
    assert!(create["responses"]["409"]["content"]["application/problem+json"].is_object());
    assert!(spec["paths"]["/notes/{id}"]["delete"]["responses"]["204"].is_object());

    let schema = &create["requestBody"]["content"]["application/json"]["schema"];
    let schema = schema["$ref"]
        .as_str()
        .and_then(|reference| reference.strip_prefix('#'))
        .and_then(|pointer| spec.pointer(pointer))
        .unwrap_or(schema);
    assert_eq!(schema["properties"]["title"]["minLength"], json!(1));
    assert_eq!(
        request(&app, "GET", "/docs", None).await.status(),
        StatusCode::OK
    );
    assert_eq!(
        request(&app, "GET", "/healthz", None).await.status(),
        StatusCode::OK
    );

    let output = std::process::Command::new(env!("CARGO_BIN_EXE_{{project_name}}"))
        .args(["openapi", "--database-url", "unused-for-export"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let exported: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(exported, spec);
}
