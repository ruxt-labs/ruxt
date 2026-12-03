use ruxt::routing::get_with;
use ruxt::{ApiError, ApiRouter, Created, Json, NoContent, Path, Query, axum::extract::State};
use ruxt_db::SqlitePool;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Serialize, JsonSchema, sqlx::FromRow)]
struct Note {
    id: i64,
    title: String,
    body: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NoteInput {
    #[schemars(length(min = 1, max = 120))]
    title: String,
    #[schemars(length(max = 10_000))]
    body: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
struct NotePath {
    #[schemars(range(min = 1))]
    id: i64,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PageQuery {
    #[serde(default = "default_limit")]
    #[schemars(range(min = 1, max = 100))]
    limit: i64,
    #[serde(default)]
    #[schemars(range(min = 0))]
    after_id: i64,
}

#[derive(Serialize, JsonSchema)]
struct NotePage {
    items: Vec<Note>,
    next_after_id: Option<i64>,
}

fn default_limit() -> i64 {
    25
}

pub fn routes(database: SqlitePool) -> ApiRouter {
    ApiRouter::new()
        .api_route(
            "/notes",
            get_with(list, |op| op.id("list_notes").summary("List notes")).post_with(
                create,
                |op| {
                    op.id("create_note")
                        .summary("Create a note")
                        .response::<409, ApiError>()
                },
            ),
        )
        .api_route(
            "/notes/{id}",
            get_with(read, |op| {
                op.id("get_note")
                    .summary("Get a note")
                    .response::<404, ApiError>()
            })
            .put_with(update, |op| {
                op.id("update_note")
                    .summary("Replace a note")
                    .response::<404, ApiError>()
                    .response::<409, ApiError>()
            })
            .delete_with(remove, |op| {
                op.id("delete_note")
                    .summary("Delete a note")
                    .response::<404, ApiError>()
            }),
        )
        .with_state(database)
}

async fn list(
    State(db): State<SqlitePool>,
    Query(page): Query<PageQuery>,
) -> Result<Json<NotePage>, ApiError> {
    let mut items = sqlx::query_as::<_, Note>(
        "SELECT id, title, body FROM notes WHERE id > ? ORDER BY id LIMIT ?",
    )
    .bind(page.after_id)
    .bind(page.limit + 1)
    .fetch_all(&db)
    .await
    .map_err(ApiError::internal)?;

    let next_after_id = if items.len() as i64 > page.limit {
        items.pop();
        items.last().map(|note| note.id)
    } else {
        None
    };
    Ok(Json(NotePage {
        items,
        next_after_id,
    }))
}

async fn create(
    State(db): State<SqlitePool>,
    Json(input): Json<NoteInput>,
) -> Result<Created<Note>, ApiError> {
    let note = sqlx::query_as::<_, Note>(
        "INSERT INTO notes (title, body) VALUES (?, ?) RETURNING id, title, body",
    )
    .bind(input.title)
    .bind(input.body)
    .fetch_one(&db)
    .await
    .map_err(write_error)?;
    Ok(Created(note))
}

async fn read(
    State(db): State<SqlitePool>,
    Path(path): Path<NotePath>,
) -> Result<Json<Note>, ApiError> {
    let note = sqlx::query_as::<_, Note>("SELECT id, title, body FROM notes WHERE id = ?")
        .bind(path.id)
        .fetch_optional(&db)
        .await
        .map_err(ApiError::internal)?
        .ok_or_else(missing_note)?;
    Ok(Json(note))
}

async fn update(
    State(db): State<SqlitePool>,
    Path(path): Path<NotePath>,
    Json(input): Json<NoteInput>,
) -> Result<Json<Note>, ApiError> {
    let note = sqlx::query_as::<_, Note>(
        "UPDATE notes SET title = ?, body = ? WHERE id = ? RETURNING id, title, body",
    )
    .bind(input.title)
    .bind(input.body)
    .bind(path.id)
    .fetch_optional(&db)
    .await
    .map_err(write_error)?
    .ok_or_else(missing_note)?;
    Ok(Json(note))
}

async fn remove(
    State(db): State<SqlitePool>,
    Path(path): Path<NotePath>,
) -> Result<NoContent, ApiError> {
    let result = sqlx::query("DELETE FROM notes WHERE id = ?")
        .bind(path.id)
        .execute(&db)
        .await
        .map_err(ApiError::internal)?;
    if result.rows_affected() == 0 {
        return Err(missing_note());
    }
    Ok(NoContent)
}

fn missing_note() -> ApiError {
    ApiError::not_found("No note exists with that ID.")
}

fn write_error(error: sqlx::Error) -> ApiError {
    if error
        .as_database_error()
        .is_some_and(|error| error.is_unique_violation())
    {
        return ApiError::conflict("A note with that title already exists.");
    }
    ApiError::internal(error)
}
