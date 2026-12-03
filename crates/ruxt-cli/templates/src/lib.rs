mod notes;

use ruxt::{App, axum::Router};
use ruxt_db::{Migrator, SqlitePool};

pub static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

pub fn app(database: SqlitePool) -> Router {
    application(database).into_router()
}

pub fn application(database: SqlitePool) -> App {
    App::new(env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION")).merge(notes::routes(database))
}
