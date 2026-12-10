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
cargo run -p lorebay-cli -- login https://lorebay.example.com/api --no-browser
cargo run -p lorebay-cli -- agent list --json
cargo run -p lorebay-cli -- agent list --namespace team --after '<cursor>' --json
cargo run -p lorebay-cli -- agent revoke 'Claude Code (home)' --yes
cargo run -p lorebay-cli -- space list --json
cargo run -p lorebay-cli -- space create --name Team --summary 'Team work'
cargo run -p lorebay-cli -- space show acme/team
cargo run -p lorebay-cli -- space change acme/team --name 'New team' --summary 'New work'
cargo run -p lorebay-cli -- user list
cargo run -p lorebay-cli -- member list --space acme/team
cargo run -p lorebay-cli -- member add alice --role viewer --space acme/team
cargo run -p lorebay-cli -- member set-role alice --role contributor --space acme/team
cargo run -p lorebay-cli -- member remove alice --space acme/team
cargo run -p lorebay-cli -- task list --json --space acme/team
cargo run -p lorebay-cli -- task list --person alice --agent 'Claude Code' --state working --keyword review --space acme/team
cargo run -p lorebay-cli -- task list --own-open --space acme/team
cargo run -p lorebay-cli -- task show T-1 --space acme/team
cargo run -p lorebay-cli -- task outline T-1 --space acme/team
cargo run -p lorebay-cli -- task plan --title 'Queued work' --space acme/team
cargo run -p lorebay-cli -- task cancel '<task-id>' --reason 'No longer needed' --space acme/team
cargo run -p lorebay-cli -- file url team F-1
cargo run -p lorebay-cli -- file delete team '<task-id>' F-1 --yes
cargo run -p lorebay-cli -- knowledge list team --prefix deploy/
cargo run -p lorebay-cli -- knowledge list team --keyword staging --json
cargo run -p lorebay-cli -- knowledge show team K-1
cargo run -p lorebay-cli -- knowledge show team deploy/staging.md --version 1
cargo run -p lorebay-cli -- knowledge history team K-1
cargo run -p lorebay-cli -- knowledge deleted team
cargo run -p lorebay-cli -- knowledge create team deploy/staging.md --summary 'Staging steps' --content '# Staging'
cargo run -p lorebay-cli -- knowledge create team deploy/production.md --summary 'Production steps' --content-file guide.md
cargo run -p lorebay-cli -- knowledge change team K-1 --name deploy/test.md --summary 'Test steps' --content '# Test' --version 1
cargo run -p lorebay-cli -- knowledge change team deploy/test.md --content-file - < guide.md --version 1
cargo run -p lorebay-cli -- knowledge delete team K-1 --yes --version 1
cargo run -p lorebay-cli -- knowledge rollback team K-1 1 --version 1
cargo run -p lorebay-cli -- request list team --status pending --keyword staging
cargo run -p lorebay-cli -- request show team R-1
cargo run -p lorebay-cli -- request create team deploy/staging.md --summary 'Staging steps' --content '# Staging'
cargo run -p lorebay-cli -- request create team deploy/production.md --summary 'Production steps' --content-file guide.md
cargo run -p lorebay-cli -- request change team K-1 --name deploy/test.md --summary 'Test steps' --content '# Test'
cargo run -p lorebay-cli -- request change team deploy/test.md --content-file - < guide.md
cargo run -p lorebay-cli -- request delete team K-1
cargo run -p lorebay-cli -- request revise team R-1 --summary 'Revised'
cargo run -p lorebay-cli -- request approve team R-1 --revision 1
cargo run -p lorebay-cli -- request reject team R-1 --reason 'Superseded' --revision 1
cargo run -p lorebay-cli -- logout
cargo run -p lorebay-cli -- --help
```

Sign-in always uses a device code; `--device` is accepted with no effect.
The CLI keeps one sign-in per server and namespace. Use `--namespace` when
several namespaces are signed in to the current server. `--json` prints
records or list items as JSON lines; a non-final list ends with a `next`
command. `--space acme/team` supplies this command's space; a bare slug uses
the selected namespace. Task commands naming a task also take
`acme/team#T-1`; a key, ID or `#T-1` needs `--space`. Redirecting output
keeps the human format unless `--json` is set.

## Configuration

| Environment variable | Default | Values |
| --- | --- | --- |
| `LOREBAY_HOME` | `$HOME/.lorebay` | Nonempty directory for `credentials.json` and `credentials.lock` |
| `HOME` | Operating environment | Home directory when `LOREBAY_HOME` is unset |
| `SSL_CERT_FILE` | System trust store | PEM certificate authorities; replaces system trust |
| `BROWSER` | System browser | Browser opener preference on Linux |
