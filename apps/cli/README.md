# lorebay
The Lorebay CLI. In agent shells, person changes await approval (exit 5, link).
## Usage
On Linux, get `lorebay` from a release, as the [root README](../../README.md#getting-started) shows. Elsewhere, install it with Cargo at the server's release tag.
```bash
cargo install --locked --git https://github.com/lorebayai/lorebay --tag v0.1.4 lorebay-cli
```
From the repo root (installed `lorebay` replaces `cargo run -p lorebay-cli --`):
```bash
moon run apps/cli:format apps/cli:lint apps/cli:build apps/cli:integration
cargo run -p lorebay-cli -- login --server https://lorebay.example.com/api --no-browser
cargo run -p lorebay-cli -- status # or: profile show --json
cargo run -p lorebay-cli -- profile change --name 'Sam Ortiz' --time-zone America/New_York
cargo run -p lorebay-cli -- account delete # confirm in the browser
cargo run -p lorebay-cli -- namespace list # or: namespace join-prompt acme --tool codex --prompt-only
cargo run -p lorebay-cli -- agent list --json
cargo run -p lorebay-cli -- agent ok Alpha --space acme/team --no-wait # or: agent add-run Alpha
cargo run -p lorebay-cli -- goal set --outcome "Launch the partner program" --check "10 partners live" --due 2026-12-05 --space acme/team
cargo run -p lorebay-cli -- goal list --space acme/team
cargo run -p lorebay-cli -- goal confirm G-1 --space acme/team # or: goal not-yet G-1 --reason "The EU page isn't live"
cargo run -p lorebay-cli -- goal drop G-1 --reason "Partner pulled out" --space acme/team --yes
cargo run -p lorebay-cli -- goal check G-1 C-1 --reading '117 ms' --evidence https://ci.example.com/runs/4821 --wording-version 1 --space acme/team
cargo run -p lorebay-cli -- goal join G-1 --space acme/team # or: goal release G-1 --reason "Wrong goal" --space acme/team
cargo run -p lorebay-cli -- goal round G-1 --headline "Drafting launch email" --space acme/team # or: goal plan G-1 --reason "Initial plan" --body-file plan.json
cargo run -p lorebay-cli -- space list --visibility open --json
cargo run -p lorebay-cli -- space create Team --slug team --visibility private # or: space change acme/team --visibility open --joining-role viewer
cargo run -p lorebay-cli -- space join-prompt acme/team --tool codex --prompt-only
cargo run -p lorebay-cli -- space join acme/team # or: space use acme/team
cargo run -p lorebay-cli -- space join-as-owner acme/payroll --yes # or: space leave acme/team --yes
cargo run -p lorebay-cli -- export --space acme/team --to ./team.zip
cargo run -p lorebay-cli -- person list # or: person add 'Lee Park' --username lee
cargo run -p lorebay-cli -- person change <person-id> --role admin # or: person remove lee
cargo run -p lorebay-cli -- server setup-link <person-id> # confirm in the browser to reset the person's sign-in
cargo run -p lorebay-cli -- member list --space acme/team
cargo run -p lorebay-cli -- member add alice --space acme/team # or: member change alice --role contributor --space acme/team
cargo run -p lorebay-cli -- member remove alice --space acme/team --yes
cargo run -p lorebay-cli -- task list --own --person alice --agent '<agent-id>' --goal G-1 --state working --keyword review --space acme/team
cargo run -p lorebay-cli -- task show T-1 --space acme/team --results # or: task not-me T-1 --space acme/team --decision <id>
cargo run -p lorebay-cli -- task ask-sponsor T-1 --space acme/team --words 'Is the review still running?'
cargo run -p lorebay-cli -- task checkpoint T-1 --headline "Draft ready" --steps 3/7 --space acme/team # or: task start --title 'Refund letter' --space acme/team, task create --parent T-1 --title 'Check amount', task claim T-2
cargo run -p lorebay-cli -- comment add T-1 --body 'Looks good' --space acme/team
cargo run -p lorebay-cli -- task change T-1 --title 'Refund letter v2' --goal G-1 --space acme/team # or: task cancel '<task-id>' --reason 'No longer needed' --yes --space acme/team
cargo run -p lorebay-cli -- file upload T-1 ./deck.pptx --description 'Launch deck' --space acme/team # or: file link T-1 https://example.com/spec, file download F-1 --to ./downloads, file delete F-1 --version 1 --reason 'No longer needed' --yes
cargo run -p lorebay-cli -- file list --space acme/team # or: file storage --space acme/team, or file search 'launch notes' --space acme/team
cargo run -p lorebay-cli -- pin list --space acme/team --kind file
cargo run -p lorebay-cli -- pin add 'acme/team#F-1' --version 1
cargo run -p lorebay-cli -- pin move F-1 --space acme/team --to 1 # or: pin remove F-1 --space acme/team
cargo run -p lorebay-cli -- knowledge list deploy/ --space acme/team # or: knowledge list --keyword review --space acme/team, or knowledge show K-1 --space acme/team --version 1
cargo run -p lorebay-cli -- knowledge rule 'acme/team#K-1' --version 1 --rule true # or: knowledge rules --space acme/team --json
cargo run -p lorebay-cli -- knowledge proposals --space acme/team --by folder
cargo run -p lorebay-cli -- knowledge write deploy/staging.md --space acme/team --summary 'Staging steps' --content '# Staging'
cargo run -p lorebay-cli -- knowledge edit K-1 --space acme/team --content-file - --version 2 < guide.md
cargo run -p lorebay-cli -- knowledge move K-1 --space acme/team --to deploy/production.md
cargo run -p lorebay-cli -- knowledge remove K-1 --space acme/team --yes --version 1 # or: knowledge restore K-1 --space acme/team --version 1, or knowledge not-me K-1 --space acme/team --version 2, or --mark <mark>
cargo run -p lorebay-cli -- knowledge health --space acme/team # or: knowledge up-to-date K-1 --space acme/team, or knowledge review-date K-1 --space acme/team --on 2026-11-01
cargo run -p lorebay-cli -- request list # or: request show 'acme/team#R-1', request not-me 'acme/team#R-1', inbox list, inbox show up_7kd2
cargo run -p lorebay-cli -- request create deploy/staging.md --space acme/team --summary 'Staging steps' --content-file guide.md
cargo run -p lorebay-cli -- request change K-1 --space acme/team --version 1 --content '# Test' # or: request delete K-1 --space acme/team --version 1
cargo run -p lorebay-cli -- request revise R-1 --space acme/team --proposal-id <proposal-uuid> --summary 'Revised'
cargo run -p lorebay-cli -- knowledge approve <proposal-uuid> --space acme/team --hash <hash> --no-wait # a Rule change exits 5
cargo run -p lorebay-cli -- knowledge decline <proposal-uuid> --space acme/team --reason not_needed --text 'Superseded' --hash <hash>
cargo run -p lorebay-cli -- request approve lorebay.example.com/r/7hq2xk4p # or: request answer R-3 'Ship the stable release' --space acme/team
cargo run -p lorebay-cli -- search T-41 --space acme/team
cargo run -p lorebay-cli -- context show --space acme/team # or: context set --space acme/team --revision <rev> --body-file - < notes.md
cargo run -p lorebay-cli -- open https://lorebay.example.com/acme/team/tasks/T-1
cargo run -p lorebay-cli -- feed list --space acme/team --since 2026-11-18
cargo run -p lorebay-cli -- audit list --actor people --csv
cargo run -p lorebay-cli -- logout # or: logout --device sam-laptop
```
`login` uses a device code, last server or prompt, and optional `--namespace`.
`login`/`space use` sets the namespace ID; `--namespace` overrides. Agent shells
act as agents (`--rationale` on request create/change/delete; revise optional).
Fresh sign-in opens a browser; signing in again ends that device's prior one.
`--json` prints JSON lines, including counts for `task history` and `pin list`, and `next` when more results are available.
`member list` nests agents. `--space` takes a slug or `<namespace>/<space>`.
`request approve` can use the last review for an unedited approval. Edits require `--version` (the `approval_version` from `request show --json`) or `--hash`. With `--hash`, use the request ID or review the request first.
Both approval commands can edit a single Knowledge creation or change with `--path`, `--name` (empty clears it), `--summary`, `--content`, or `--content-file` (`--body-file`).
Approving a join opens the browser (`--no-wait` exits 5). Approvals return a browser link (exit 5). `request decline` accepts Knowledge proposals, joins and Approvals.
Use refs (`acme/team#T-1`) or URLs for records. People default to `space use`; agents use session keys.
`request list`, `agent ok`, `goal list` and `feed list` cover the namespace. Request IDs need no space; `open` checks requests first.
`request list --relayed` lists decisions agents recorded in your name, optionally narrowed by `--space` or `--agent`.
Agent IDs survive renames; `agent show` keeps history. `agent ok` opens browser. Removal asks first in a terminal; elsewhere it needs `--yes`; last link is kept;
`disconnect`/`--sponsor` need manage.
`space join-prompt --tool <tool>` gives what connects a tool, or the prompt once it is connected, and keeps it as your last named tool. Omit it for a connected tool's, else the last named one's, else to choose in a terminal (exit 2 otherwise). `--prompt-only` prints the text to paste.
Org spaces default to Open. `member add` uses the joining role unless you supply `--role`; `space change --adders contributors` lets Contributors add people.
`space change --agent-ok` and `--agent-role` apply to future agent joins. `space rotate-join-code` leaves members connected.
Downloads save in `--to`; `--replace` overwrites. `goal check --file` attaches evidence and `file remove` removes a check file. `file restore F-1 --version 1` lets a space lead copy a version of a Done task's file. `file compare F-1 v1 v2` shows line changes in text versions. `file report F-1` says a link doesn't open for you and `file withdraw-report F-1` takes it back.
`file upload` stores task files (resuming on rerun); `file link` adds `--copy`.
Knowledge opens old paths with the current path in `moved_notice`; History shows path/title changes. `--name` sets the title; `move --to` sets the path.
Move and restore read the current revision. Edit, remove and Rule use `--version`. `--rule false` unmarks. Contributors propose and leads write. Rule approvals step up. `context` takes `--revision` and accepts text through `--body-file -`.
## Configuration
| Environment variable | Default | Values |
| --- | --- | --- |
| `LOREBAY_HOME`, `HOME` | `$HOME/.lorebay`, OS env | Nonempty directory for `credentials.json`, `credentials.lock` and `agents/` (`LOREBAY_HOME` defaults to `$HOME/.lorebay`); `HOME` always holds Codex's and Antigravity's `.lorebay/agent-shells/` |
| `LOREBAY_RUN_CREDENTIAL`, `LOREBAY_SERVER` | Unset | A run's secret `<client_id>.<credential>`, which puts its agent ahead of any other sign-in and is never saved, and its server's host name or API base, refused before any call if it isn't one or could hold a secret: an empty host label, a last host label of 43 or more characters, or a path part of 43 or more base64url characters |
| `LOREBAY_TOKEN`, `LOREBAY_SERVER` | Unset | An opaque personal-token secret, stored and sent by scripts exactly as printed without taking it apart, and its server; used without saving or refreshing credentials. An unattended run takes precedence; an agent shell refuses the token. Paths use the namespace ID carried by the secret; status reads the namespace name from the server. |
| `LOREBAY_CONNECT_TIMEOUT`, `LOREBAY_RETRY_FOR`, `LOREBAY_LOCK_WAIT`, `LOREBAY_AGENT_SHELL_TIMEOUT`, `LOREBAY_AGENT_SHELL_OUTPUT` | `10s`, `60s`, `15s`, `5s`, `64KiB` | Person-local waits and bounds using unit text (`ms`/`s`/`m`/`h`/`d` or `B`/`KB`/`KiB`/`MB`/`MiB`/`GB`/`GiB`): connect timeout, lock wait and helper timeout `100ms`–`5m`; `503 idempotency.in_progress` retry window `1s`–`1h`; helper stdout cap `1KiB`–`16MiB` |
| `SSL_CERT_FILE` | System trust store | PEM certificate authorities; replaces system trust |
| `LOREBAY_END_SIGN_IN_TIMEOUT_SECONDS` | `5` | Whole seconds from 1 to 60 that `login` spends ending the replaced sign-in after its result, or cancelling a pending device sign-in on Ctrl-C |
| `BROWSER` | System browser | Browser opener preference on Linux |
