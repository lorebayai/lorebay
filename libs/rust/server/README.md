# lorebay-server

`lorebay-server` builds a server from the OSS crates. A host calls
`Server::builder(config)`, sets an adapter for any port whose default it
replaces, adds its own routes, MCP tools, jobs, change consumers,
notification types, migrations and surfaces, then calls `run()` to serve
on `server.bind`. The crate also holds the org directory and release gates
ports, `OrgDirectory` and `ReleaseGates`, with their defaults, and its
create migration. `build().await?` creates the data directory, opens the
database, loads the optional users file and signing key, and constructs the
library and auth states. With no users file it uses an empty user list.
`consent_pages` supplies the host's embedded pages; `local_files` holds the
current URL-based file store. Schema migration wiring remains separate.

## Usage

Run from the repository root:

```bash
moon run libs/rust/server:format libs/rust/server:lint libs/rust/server:build libs/rust/server:integration
```

## Configuration

| Key | Default | Meaning |
| --- | --- | --- |
| `server.bind` | `127.0.0.1:8080` | The address the public listener binds |
| `database_url` | None | Use SQLite in the data directory, or the supplied Postgres URL |
| `data_directory` | `data` | Database, signing keys and local file storage |
| `public_url` | `http://127.0.0.1:8080` | Public origin for library and file URLs |
| `users_file` | None | Optional YAML or JSON users file |
| `auth` | Current sign-in defaults | Public origin, token lifetimes, sign-in and registration limits |
| `upload_url_lifetime_seconds` | `900` | Upload and download URL lifetime |
| `upload_size_limit_bytes` | `5000000000` | Maximum upload size |
| `upload_concurrency_limit` | `4` | Concurrent uploads |
| `upload_idle_timeout_seconds` | `30` | Upload read timeout |
| `abandoned_file_lifetime_seconds` | `86400` | Abandoned file cleanup age |
| `orphaned_file_lifetime_seconds` | `86400` | Orphaned file cleanup age |
