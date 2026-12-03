# Notes application

In this tutorial you will create an application, run it with SQLite, and send requests to create, read, replace, and delete a note. You need a [Ruxt checkout](../install.md).

## Generate and run the application

Run these commands from the Ruxt repository root. Use a fresh path for `.work/notes-api`.

```text
cargo run --locked -p ruxt-cli -- new .work/notes-api
cd .work/notes-api
cargo generate-lockfile
cargo run --locked -- serve
```

The generator creates a standalone application with local Ruxt dependencies. `serve` binds to `127.0.0.1:3000`, creates `ruxt.db` in the working directory, and applies the embedded migration before handling HTTP requests. Check the server response in another terminal.

```sh
curl -sS http://127.0.0.1:3000/healthz
```

```json
{"status":"ok"}
```

In PowerShell, use `Invoke-RestMethod http://127.0.0.1:3000/healthz`.

## Create a note and get its ID

```sh
curl -i -H 'Content-Type: application/json' \
  --data '{"title":"Release","body":"Write the release notes"}' \
  http://127.0.0.1:3000/notes
```

In PowerShell, send the same request with `Invoke-RestMethod`.

```powershell
$note = Invoke-RestMethod http://127.0.0.1:3000/notes -Method Post -ContentType 'application/json' -Body '{"title":"Release","body":"Write the release notes"}'
$note
```

Expect `201 Created` and an object with `id`, `title`, and `body` fields. The first note in a fresh database has `id = 1`. Repeating the request with the same title returns `409 Conflict`.

## Read and replace the note

Use the `id` from the create response in place of `1`. `PUT` replaces both fields of the note.

```sh
curl -sS http://127.0.0.1:3000/notes/1
curl -sS -X PUT -H 'Content-Type: application/json' \
  --data '{"title":"Release","body":"Check OpenAPI before publishing"}' \
  http://127.0.0.1:3000/notes/1
curl -sS 'http://127.0.0.1:3000/notes?limit=1&after_id=0'
```

```powershell
$noteUrl = "http://127.0.0.1:3000/notes/$($note.id)"
Invoke-RestMethod $noteUrl
Invoke-RestMethod $noteUrl -Method Put -ContentType 'application/json' -Body '{"title":"Release","body":"Check OpenAPI before publishing"}'
Invoke-RestMethod 'http://127.0.0.1:3000/notes?limit=1&after_id=0'
```

The list is ordered by `id`. Pass `next_after_id` as `after_id` for the next page. A `null` value for `next_after_id` marks the end of the list.

## Delete the note and check the response

```sh
curl -i -X DELETE http://127.0.0.1:3000/notes/1
curl -i http://127.0.0.1:3000/notes/1
```

In PowerShell, delete the note with `Invoke-RestMethod $noteUrl -Method Delete`. Deleting it returns `204 No Content`. Reading it again returns `404 Not Found` with a [Problem Details object](../errors.md).

To explore the methods and parameters, open [Scalar at /docs](http://127.0.0.1:3000/docs). When you finish, stop the server with Ctrl+C. In the application directory, run `cargo test --locked` or continue to [adding a migration](tag-migration.md).
