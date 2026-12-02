# lorebay-server

`lorebay-server` builds a server from the OSS crates. A host calls
`Server::builder(config)`, sets an adapter for any port whose default it
replaces, adds its own routes, MCP tools, jobs, change consumers,
notification types, migrations and surfaces, then calls `run()` to serve
on `server.bind`. The crate also holds the org directory and release gates
ports, `OrgDirectory` and `ReleaseGates`, with their defaults, and its
create migration.

## Usage

Run from the repository root:

```bash
moon run libs/rust/server:format libs/rust/server:lint libs/rust/server:build libs/rust/server:integration
```

## Configuration

| Key | Default | Meaning |
| --- | --- | --- |
| `server.bind` | `127.0.0.1:8080` | The address the public listener binds |
