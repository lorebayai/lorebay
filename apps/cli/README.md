# lorebay

The command-line client for people using Lorebay.
## Usage
On Linux, get `lorebay` from a release, as the [root README](../../README.md#getting-started) shows; elsewhere, install it
with Cargo at the server's release tag:

```bash
cargo install --locked --git https://github.com/lorebayai/lorebay --tag v0.1.4 lorebay-cli
```

From the repo root (installed `lorebay` replaces `cargo run -p lorebay-cli --`):

```bash
moon run apps/cli:format apps/cli:lint apps/cli:build apps/cli:integration
cargo run -p lorebay-cli -- login --server https://lorebay.example.com/api --no-browser
cargo run -p lorebay-cli -- agent list --json
cargo run -p lorebay-cli -- agent disconnect '<agent-id>' --yes
cargo run -p lorebay-cli -- agent disconnect-sign-in '<sign-in-id>' --yes
cargo run -p lorebay-cli -- space list --json
cargo run -p lorebay-cli -- space create Team
cargo run -p lorebay-cli -- space join-prompt acme/team --tool codex --prompt-only
cargo run -p lorebay-cli -- space show acme/team
cargo run -p lorebay-cli -- space change acme/team --name 'New team' --about 'New work'
cargo run -p lorebay-cli -- person list
cargo run -p lorebay-cli -- member list --space acme/team
cargo run -p lorebay-cli -- member add alice --role viewer --space acme/team
cargo run -p lorebay-cli -- member change alice --role contributor --space acme/team
cargo run -p lorebay-cli -- member remove alice --space acme/team --yes
cargo run -p lorebay-cli -- task list --own --person alice --agent '<agent-id>' --state working --keyword review --space acme/team
cargo run -p lorebay-cli -- task show T-1 --space acme/team
cargo run -p lorebay-cli -- task outline T-1 --space acme/team
cargo run -p lorebay-cli -- task list --space acme/team
cargo run -p lorebay-cli -- task cancel '<task-id>' --reason 'No longer needed' --yes --space acme/team
cargo run -p lorebay-cli -- file download F-1 --space acme/team --to ./downloads
cargo run -p lorebay-cli -- file download 'acme/team#F-1' --replace
cargo run -p lorebay-cli -- knowledge list deploy/ --space acme/team
cargo run -p lorebay-cli -- knowledge show K-1 --space acme/team --version 1
cargo run -p lorebay-cli -- knowledge history 'acme/team#K-1'
cargo run -p lorebay-cli -- knowledge rule 'acme/team#K-1' --version 1 --rule true
cargo run -p lorebay-cli -- knowledge rules --space acme/team --json
cargo run -p lorebay-cli -- knowledge write deploy/staging.md --space acme/team --summary 'Staging steps' --content '# Staging'
cargo run -p lorebay-cli -- knowledge edit K-1 --space acme/team --content-file - --version 2 < guide.md
cargo run -p lorebay-cli -- knowledge move K-1 --space acme/team --to deploy/production.md
cargo run -p lorebay-cli -- knowledge remove K-1 --space acme/team --yes --version 1
cargo run -p lorebay-cli -- knowledge restore K-1 --space acme/team --version 1
cargo run -p lorebay-cli -- request list --space acme/team --status pending --keyword staging
cargo run -p lorebay-cli -- request show 'acme/team#R-1'
cargo run -p lorebay-cli -- request create deploy/staging.md --space acme/team --summary 'Staging steps' --content-file guide.md
cargo run -p lorebay-cli -- request change K-1 --space acme/team --version 1 --content '# Test'
cargo run -p lorebay-cli -- request delete K-1 --space acme/team --version 1
cargo run -p lorebay-cli -- request revise R-1 --space acme/team --proposal-id <proposal-uuid> --summary 'Revised'
cargo run -p lorebay-cli -- knowledge approve <proposal-uuid> --space acme/team --hash <hash>
cargo run -p lorebay-cli -- knowledge decline <proposal-uuid> --space acme/team --reason not_needed --text 'Superseded' --hash <hash>
cargo run -p lorebay-cli -- request decline R-2 --space acme/team --reason 'Not now'
cargo run -p lorebay-cli -- request answer R-3 'Ship the stable release' --space acme/team
cargo run -p lorebay-cli -- request answer '<request-id>' --option '<option-id>'
cargo run -p lorebay-cli -- open https://lorebay.example.com/acme/team/tasks/T-1
cargo run -p lorebay-cli -- audit list --actor people --csv
cargo run -p lorebay-cli -- logout
```

Sign-in uses a device code (`--device` has no effect), one per server and
namespace (`--namespace`). `--json` prints JSON lines and a `next` line;
multiple task continuations go to stderr. `member list` nests each person's
agents in its Agents column and JSON. `--space` takes a slug or
`<namespace>/<space>`. `request approve` and `request decline` take Approval or
single Knowledge proposal keys or IDs; read UUID and hash before deciding.
`request answer` takes written text or `--option <id>`, reads the Question,
binds its version, prints a receipt; revision names parent and `--proposal-id`.
Task, Knowledge, request and file targets take references like `acme/team#T-1`;
keys, IDs and `#T-1` need `--space`, except answering or withdrawing a request
by UUID in the selected namespace. `open` prints what a short link, address or
reference names as its read does, a request before its target, and refuses
another server's link unread; output stays human unless `--json` is set.
`member remove` previews effects, then prompts on a terminal or uses `--yes`.

Agent IDs survive renames and connections; `agent show` includes metadata and retained endings. Disconnection and removal preview in a terminal unless you use `--yes`.
A single agent's last usable connection is protected. `remove` and `decline` take `--space`; `disconnect` and `remove --sponsor` require `manage_agents`.

`space join-prompt --tool <tool>` gives connection steps; omission selects a
live tool or prompts in a terminal (exit 2 otherwise). `--prompt-only` prints
only the text to paste. Nothing is remembered. Agents join through HTTP/MCP,
consent and approvals. `space rotate-join-code` leaves members connected;
`space change --agent-ok` and `--agent-role` set future joins.

Downloads use the current version and a safe response filename in the existing `--to` directory (default: current).
Only `--replace` permits replacement. Knowledge targets take paths, keys, IDs or text references;
`--name` sets the display name; `knowledge move --to` changes the path.
Edit, remove and Rule marks take the current `--version`; restore selects a historical one.
Move and restore read the current version before writing; `--rule false` unmarks.
File uploads, deletions and deleted Knowledge listings have no CLI commands.

## Configuration

| Environment variable | Default | Values |
| --- | --- | --- |
| `LOREBAY_HOME` | `$HOME/.lorebay` | Nonempty directory for `credentials.json` and `credentials.lock` |
| `HOME` | Operating environment | Home directory when `LOREBAY_HOME` is unset |
| `SSL_CERT_FILE` | System trust store | PEM certificate authorities; replaces system trust |
| `BROWSER` | System browser | Browser opener preference on Linux |
