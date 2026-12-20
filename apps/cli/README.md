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
cargo run -p lorebay-cli -- agent ok Alpha --space acme/team --no-wait
cargo run -p lorebay-cli -- agent disconnect '<agent-id>' --yes
cargo run -p lorebay-cli -- agent disconnect-sign-in '<sign-in-id>' --yes
cargo run -p lorebay-cli -- space list --json
cargo run -p lorebay-cli -- space create Team
cargo run -p lorebay-cli -- space join-prompt acme/team --tool codex --prompt-only
cargo run -p lorebay-cli -- space show acme/team
cargo run -p lorebay-cli -- space join-as-owner acme/payroll --yes
cargo run -p lorebay-cli -- export --space acme/team --to ./team.zip
cargo run -p lorebay-cli -- person list
cargo run -p lorebay-cli -- member list --space acme/team
cargo run -p lorebay-cli -- member add alice --role viewer --space acme/team
cargo run -p lorebay-cli -- member change alice --role contributor --space acme/team
cargo run -p lorebay-cli -- member remove alice --space acme/team --yes
cargo run -p lorebay-cli -- task list --own --person alice --agent '<agent-id>' --state working --keyword review --space acme/team
cargo run -p lorebay-cli -- task show T-1 --space acme/team
cargo run -p lorebay-cli -- task outline T-1 --space acme/team
cargo run -p lorebay-cli -- task history T-1 --space acme/team
cargo run -p lorebay-cli -- task cancel '<task-id>' --reason 'No longer needed' --yes --space acme/team
cargo run -p lorebay-cli -- file download F-1 --space acme/team --to ./downloads
cargo run -p lorebay-cli -- file download 'acme/team#F-1' --replace
cargo run -p lorebay-cli -- pin list --space acme/team --kind file
cargo run -p lorebay-cli -- pin add 'acme/team#F-1' --version 1
cargo run -p lorebay-cli -- pin move F-1 --space acme/team --to 1
cargo run -p lorebay-cli -- pin remove F-1 --space acme/team
cargo run -p lorebay-cli -- knowledge list deploy/ --space acme/team
cargo run -p lorebay-cli -- knowledge show K-1 --space acme/team --version 1
cargo run -p lorebay-cli -- knowledge history 'acme/team#K-1'
cargo run -p lorebay-cli -- knowledge rule 'acme/team#K-1' --version 1 --rule true
cargo run -p lorebay-cli -- knowledge rules --space acme/team --json
cargo run -p lorebay-cli -- knowledge proposals --space acme/team --by folder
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
cargo run -p lorebay-cli -- request approve lorebay.example.com/r/7hq2xk4p
cargo run -p lorebay-cli -- request answer R-3 'Ship the stable release' --space acme/team
cargo run -p lorebay-cli -- request answer '<request-id>' --option '<option-id>'
cargo run -p lorebay-cli -- context show --space acme/team
cargo run -p lorebay-cli -- context set --space acme/team --revision <rev> --body-file - < notes.md
cargo run -p lorebay-cli -- open https://lorebay.example.com/acme/team/tasks/T-1
cargo run -p lorebay-cli -- audit list --actor people --csv
cargo run -p lorebay-cli -- logout
```

Use device codes to sign in per server and namespace (`--namespace`).
The `--device` flag has no effect. Commands that need a fresh sign-in open the browser for confirmation and continue under the same sign-in and request key.
`--json` prints JSON lines, including counts for `task history` and `pin list`, and `next` when more results are available. Multiple task continuations go to stderr.
`member list` nests agents in its Agents column and JSON. `--space` takes a slug or `<namespace>/<space>`.
`request approve`/`decline` decide Approvals or single Knowledge proposals;
`approve` also opens browser for join Approvals (`--no-wait` exits 5).
`request answer` takes text or `--option <id>`, reads Question, binds version,
prints a receipt. Revision names the parent and `--proposal-id`.
Task, Knowledge, request, file and pin targets take text references such as `acme/team#T-1` or addresses. Short links require server support. Keys and IDs need `--space` unless answering, approving or withdrawing by request ID.
`open` reads targets (requests first), refusing other servers; `remove` prompts.
Agent IDs survive renames/connections; `agent show` keeps history. `agent ok`
`[--space] [--no-wait]` opens browser for a lead OK. Removal prompts unless
`--yes`; last usable link is protected; `disconnect`/`--sponsor` need manage.
`space join-prompt --tool <tool>` gives connection steps. Omit the tool to select a live one or prompt in a terminal (exit 2 otherwise). `--prompt-only` prints the text to paste. Nothing is remembered.
Agents join through HTTP/MCP, consent and approvals. `space rotate-join-code` leaves members connected. `space change --agent-ok` and `--agent-role` set future joins.
Downloads save in `--to`; `--replace` overwrites; no file upload/delete/trash.
Knowledge targets also take paths. `--name` sets the name and `move --to` sets the path.
Move and restore read the current revision. Edit, remove and Rule use `--version`. Restore takes the prior revision. `--rule false` unmarks. Contributors propose and leads write.
`proposals` lists open proposals; Rule approvals step up. `context` takes
`--revision`; prefer `--body-file -`; `.lorebay` stores only IDs for retries.

## Configuration

| Environment variable | Default | Values |
| --- | --- | --- |
| `LOREBAY_HOME` | `$HOME/.lorebay` | Nonempty directory for `credentials.json` and `credentials.lock` |
| `HOME` | Operating environment | Home directory when `LOREBAY_HOME` is unset |
| `SSL_CERT_FILE` | System trust store | PEM certificate authorities; replaces system trust |
| `BROWSER` | System browser | Browser opener preference on Linux |
