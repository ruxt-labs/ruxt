use ruxt_db::{Migrator, connect, migrate, rollback};

static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

#[tokio::test]
async fn undoing_the_tag_migration_keeps_the_existing_note()
-> Result<(), Box<dyn std::error::Error>> {
    let pool = connect("sqlite::memory:").await?;
    migrate(&pool, &MIGRATOR).await?;

    let note_id: i64 =
        sqlx::query_scalar("INSERT INTO notes (title, body) VALUES (?, ?) RETURNING id")
            .bind("Release")
            .bind("Write the release notes")
            .fetch_one(&pool)
            .await?;
    sqlx::query("INSERT INTO note_tags (note_id, label) VALUES (?, ?)")
        .bind(note_id)
        .bind("work")
        .execute(&pool)
        .await?;

    rollback(&pool, &MIGRATOR, 1).await?;
    let title: String = sqlx::query_scalar("SELECT title FROM notes WHERE id = ?")
        .bind(note_id)
        .fetch_one(&pool)
        .await?;
    assert_eq!(title, "Release");

    let tables: i64 =
        sqlx::query_scalar("SELECT count(*) FROM sqlite_schema WHERE name = 'note_tags'")
            .fetch_one(&pool)
            .await?;
    assert_eq!(tables, 0);

    migrate(&pool, &MIGRATOR).await?;
    let tags: i64 = sqlx::query_scalar("SELECT count(*) FROM note_tags")
        .fetch_one(&pool)
        .await?;
    assert_eq!(tags, 0);
    Ok(())
}
