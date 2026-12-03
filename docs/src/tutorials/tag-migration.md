# Apply and roll back a migration

Add a tag table to the [notes application](notes.md). The two migration files create and drop `note_tags`. Rolling back keeps the `notes` table and its rows. Use the tutorial database and stop the server before starting.

## Generate the two SQL files

Run this command from the Ruxt repository root.

```text
cargo run --locked -p ruxt-cli -- make migration add_note_tags --project .work/notes-api
```

The CLI prints two paths with the same version number. Copy the following SQL into `*_add_note_tags.up.sql` to create the table.

```sql
{{#include ../../examples/migrations/2_add_note_tags.up.sql}}
```

The primary key prevents duplicate tags on a note. The foreign key removes a note's tags when you delete the note. Copy the reverse operation into `*_add_note_tags.down.sql`.

```sql
{{#include ../../examples/migrations/2_add_note_tags.down.sql}}
```

## Apply and undo the migration

Run these commands in the application directory.

```text
cargo run --locked -- migrate
cargo run --locked -- rollback 1
```

The first command applies the new migration after `1_create_notes`. Rolling back to `1` drops the tag table and its contents. The migration is pending again. The next `migrate` or `serve` command creates an empty tag table.

The guide's test runs the same sequence on a separate in-memory SQLite database and checks that the note survives the rollback.

```text
cargo test --locked --manifest-path docs/examples/Cargo.toml --test migrations
```

Run the test command from the Ruxt repository root. [Migration versions, storage, and order](../sqlite.md)
