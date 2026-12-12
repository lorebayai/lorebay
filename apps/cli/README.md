# lorebay

The command-line client for people using Lorebay.

## Usage

On Linux, get `lorebay` from a release, as the
[root README](../../README.md#getting-started) shows; elsewhere, install it
with Cargo at the server's release tag:

```bash
cargo install --locked --git https://github.com/lorebayai/lorebay --tag v0.1.4 lorebay-cli
```

The installed `lorebay` takes the arguments below in place of
`cargo run -p lorebay-cli --`. Run these from the repo root:

```bash
moon run apps/cli:format apps/cli:lint apps/cli:build apps/cli:integration
cargo run -p lorebay-cli -- login --server https://lorebay.example.com/api --no-browser
cargo run -p lorebay-cli -- agent list --json
cargo run -p lorebay-cli -- agent list --namespace team --after '<cursor>' --json
cargo run -p lorebay-cli -- agent disconnect '<agent-id>' --yes
cargo run -p lorebay-cli -- agent disconnect-sign-in '<sign-in-id>' --yes
cargo run -p lorebay-cli -- space list --json
cargo run -p lorebay-cli -- space create --name Team --summary 'Team work'
cargo run -p lorebay-cli -- space join-prompt acme/team
cargo run -p lorebay-cli -- space show acme/team
cargo run -p lorebay-cli -- space change acme/team --name 'New team' --summary 'New work'
cargo run -p lorebay-cli -- user list
cargo run -p lorebay-cli -- member list --space acme/team
cargo run -p lorebay-cli -- member add alice --role viewer --space acme/team
cargo run -p lorebay-cli -- member set-role alice --role contributor --space acme/team
cargo run -p lorebay-cli -- member remove alice --space acme/team
cargo run -p lorebay-cli -- task list --json --space acme/team
cargo run -p lorebay-cli -- task list --person alice --agent '<agent-id>' --state working --keyword review --space acme/team
cargo run -p lorebay-cli -- task list --own-open --space acme/team
cargo run -p lorebay-cli -- task show T-1 --space acme/team
cargo run -p lorebay-cli -- task outline T-1 --space acme/team
cargo run -p lorebay-cli -- task plan --title 'Queued work' --space acme/team
cargo run -p lorebay-cli -- task cancel '<task-id>' --reason 'No longer needed' --space acme/team
cargo run -p lorebay-cli -- file download F-1 --space acme/team --to ./downloads
cargo run -p lorebay-cli -- file download 'acme/team#F-1' --replace
cargo run -p lorebay-cli -- knowledge list --space acme/team --prefix deploy/
cargo run -p lorebay-cli -- knowledge list --space acme/team --keyword staging --json
cargo run -p lorebay-cli -- knowledge show K-1 --space acme/team --version 1
cargo run -p lorebay-cli -- knowledge history 'acme/team#K-1'
cargo run -p lorebay-cli -- knowledge create deploy/staging.md --space acme/team --summary 'Staging steps' --content '# Staging'
cargo run -p lorebay-cli -- knowledge create deploy/production.md --space acme/team --summary 'Production steps' --content-file guide.md
cargo run -p lorebay-cli -- knowledge change K-1 --space acme/team --path deploy/test.md --version 1
cargo run -p lorebay-cli -- knowledge change K-1 --space acme/team --content-file - --version 2 < guide.md
cargo run -p lorebay-cli -- knowledge delete K-1 --space acme/team --yes --version 1
cargo run -p lorebay-cli -- knowledge rollback K-1 1 --space acme/team --version 2
cargo run -p lorebay-cli -- request list --space acme/team --status pending --keyword staging
cargo run -p lorebay-cli -- request show 'acme/team#R-1'
cargo run -p lorebay-cli -- request create deploy/staging.md --space acme/team --summary 'Staging steps' --content-file guide.md
cargo run -p lorebay-cli -- request change K-1 --space acme/team --content '# Test'
cargo run -p lorebay-cli -- request delete K-1 --space acme/team
cargo run -p lorebay-cli -- request revise R-1 --space acme/team --proposal-id <proposal-uuid> --summary 'Revised'
cargo run -p lorebay-cli -- request approve <proposal-uuid> --space acme/team --revision 1
cargo run -p lorebay-cli -- request reject <proposal-uuid> --space acme/team --reason 'Superseded' --revision 1
cargo run -p lorebay-cli -- logout
cargo run -p lorebay-cli -- --help
```

Sign-in always uses a device code; `--device` is accepted with no effect.
The CLI keeps one sign-in per server and namespace. Use `--namespace` when
several namespaces are signed in to the current server. `--json` prints
records or list items as JSON lines; a non-final list ends with a `next`
command. `--space acme/team` supplies this command's space; a bare slug uses
the selected namespace. Request show/list display the parent, its waiting
person and its individual proposals. Read the proposal UUID and revision
before deciding it; revision names both the parent and `--proposal-id`.
Task, Knowledge, request and file targets also take
full text references such as `acme/team#T-1`; a key, ID or `#T-1` needs
`--space`. Redirecting output keeps the human format unless `--json` is set.

Agent IDs from `agent list` survive renames and connections; `agent show`
includes metadata and retained endings. Controls preview effects; `--yes`
confirms, naming every carried agent on shared connections. A single agent's
last usable connection is protected. `remove` takes `--space`.

Give `space join-prompt` to a connected agent. It joins over HTTP/MCP,
follows sponsor consent and waits for all approvals. Codes last until
`space rotate-join-code`, which leaves members connected. Set approvals and
roles with `space change --agent-ok` and `--agent-role`.

Downloads use the current version and a safe response filename in the existing
`--to` directory (the current directory by default). Only `--replace` permits
replacing a file. Knowledge targets take paths, keys, IDs or text references;
`--name` sets the display name, and `knowledge change --path` moves the path.
Move and field edits use separate commands, each with its current `--version`.
File uploads, deletions and deleted Knowledge listings have no CLI commands.

## Configuration

| Environment variable | Default | Values |
| --- | --- | --- |
| `LOREBAY_HOME` | `$HOME/.lorebay` | Nonempty directory for `credentials.json` and `credentials.lock` |
| `HOME` | Operating environment | Home directory when `LOREBAY_HOME` is unset |
| `SSL_CERT_FILE` | System trust store | PEM certificate authorities; replaces system trust |
| `BROWSER` | System browser | Browser opener preference on Linux |
