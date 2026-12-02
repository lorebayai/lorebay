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
cargo run -p lorebay-cli -- login https://lorebay.example
cargo run -p lorebay-cli -- login https://lorebay.example --no-browser
cargo run -p lorebay-cli -- login https://lorebay.example --device
cargo run -p lorebay-cli -- agent list --page-size 20 --output json
cargo run -p lorebay-cli -- agent list --cursor '<cursor>'
cargo run -p lorebay-cli -- agent revoke 'Claude Code (home)' --yes
cargo run -p lorebay-cli -- space list --page-size 20 --output json
cargo run -p lorebay-cli -- space create --name Team --summary 'Team work'
cargo run -p lorebay-cli -- space show SPACE-1
cargo run -p lorebay-cli -- space change SPACE-1 --name 'New team' --summary 'New work'
cargo run -p lorebay-cli -- user list
cargo run -p lorebay-cli -- member list SPACE-1 --page-size 20
cargo run -p lorebay-cli -- member add SPACE-1 alice --role viewer
cargo run -p lorebay-cli -- member set-role SPACE-1 alice --role contributor
cargo run -p lorebay-cli -- member remove SPACE-1 alice
cargo run -p lorebay-cli -- task list SPACE-1 --page-size 20 --output json
cargo run -p lorebay-cli -- task list SPACE-1 --person alice --agent 'Claude Code' --state working --keyword review
cargo run -p lorebay-cli -- task list SPACE-1 --own-open
cargo run -p lorebay-cli -- task show SPACE-1 TK-1
cargo run -p lorebay-cli -- task results SPACE-1 TK-1 --page-size 20
cargo run -p lorebay-cli -- task scratchpad SPACE-1 TK-1 --page-size 20
cargo run -p lorebay-cli -- task plan SPACE-1 --title 'Queued work'
cargo run -p lorebay-cli -- task cancel SPACE-1 '<task-id>' --reason 'No longer needed'
cargo run -p lorebay-cli -- task delete SPACE-1 '<task-id>' --yes
cargo run -p lorebay-cli -- checkpoint delete SPACE-1 '<task-id>' '<checkpoint-time>' --yes
cargo run -p lorebay-cli -- file url SPACE-1 FL-1
cargo run -p lorebay-cli -- file delete SPACE-1 '<task-id>' FL-1 --yes
cargo run -p lorebay-cli -- knowledge list SPACE-1 --prefix deploy/ --page-size 20
cargo run -p lorebay-cli -- knowledge list SPACE-1 --keyword staging --output json
cargo run -p lorebay-cli -- knowledge show SPACE-1 KN-1
cargo run -p lorebay-cli -- knowledge show SPACE-1 deploy/staging.md --version 1
cargo run -p lorebay-cli -- knowledge history SPACE-1 KN-1 --page-size 20
cargo run -p lorebay-cli -- knowledge deleted SPACE-1 --page-size 20
cargo run -p lorebay-cli -- knowledge create SPACE-1 deploy/staging.md --summary 'Staging steps' --content '# Staging'
cargo run -p lorebay-cli -- knowledge create SPACE-1 deploy/production.md --summary 'Production steps' --content-file guide.md
cargo run -p lorebay-cli -- knowledge change SPACE-1 KN-1 --name deploy/test.md --summary 'Test steps' --content '# Test' --version 1
cargo run -p lorebay-cli -- knowledge change SPACE-1 deploy/test.md --content-file - < guide.md --version 1
cargo run -p lorebay-cli -- knowledge delete SPACE-1 KN-1 --yes --version 1
cargo run -p lorebay-cli -- knowledge rollback SPACE-1 KN-1 1 --version 1
cargo run -p lorebay-cli -- request list SPACE-1 --status pending --keyword staging --page-size 20
cargo run -p lorebay-cli -- request show SPACE-1 RQ-1
cargo run -p lorebay-cli -- request create SPACE-1 deploy/staging.md --summary 'Staging steps' --content '# Staging'
cargo run -p lorebay-cli -- request create SPACE-1 deploy/production.md --summary 'Production steps' --content-file guide.md
cargo run -p lorebay-cli -- request change SPACE-1 KN-1 --name deploy/test.md --summary 'Test steps' --content '# Test'
cargo run -p lorebay-cli -- request change SPACE-1 deploy/test.md --content-file - < guide.md
cargo run -p lorebay-cli -- request delete SPACE-1 KN-1
cargo run -p lorebay-cli -- request revise SPACE-1 RQ-1 --summary 'Revised'
cargo run -p lorebay-cli -- request approve SPACE-1 RQ-1 --revision 1
cargo run -p lorebay-cli -- request reject SPACE-1 RQ-1 --reason 'Superseded' --revision 1
cargo run -p lorebay-cli -- logout
cargo run -p lorebay-cli -- --help
```

## Configuration

| Environment variable | Default | Values |
| --- | --- | --- |
| `LOREBAY_HOME` | `$HOME/.lorebay` | Nonempty directory for `credentials.json` and `credentials.lock` |
| `HOME` | Operating environment | Home directory when `LOREBAY_HOME` is unset |
| `SSL_CERT_FILE` | System trust store | PEM certificate authorities; replaces system trust |
| `BROWSER` | System browser | Browser opener preference on Linux |

## Docs

Start at the [docs overview](../../docs/overview.md).
