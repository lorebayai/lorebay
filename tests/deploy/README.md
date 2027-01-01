# Deployment tests

Qualify local release files as an operator, a person and an agent through
Docker Compose, native Debian 12 and native Ubuntu 26.04. The suite drives
executables, deployment tools, the CLI, HTTP and Chromium over HTTPS.

Docker Compose, native Debian 12 and native Ubuntu 26.04 run the shared
[team journeys](../e2e/README.md) (all except `org-rename.test.ts` and
`web-adapters.test.ts`, which require features outside an installed server and
run in nightly), one container per journey file to preserve nginx's per-caller
limits, plus large-file streaming, upload folder modes, access log redaction,
body cap, certificate replacement and restart persistence. A dedicated
`setup_checks` Docker-in-Docker stage qualifies `lorebay-server` (`setup`
refusals, resume after SIGTERM, passthrough, signed-in Server admin, secret
permissions/audits, idempotent second `setup`, and `restart` config checks).
Native Debian 12 and Ubuntu 26.04 also run install refusals (including Node.js
26 checks), edge policy and rate checks, service and container restarts and
uninstall checks.

## Usage

Use x86_64 Linux, Python 3.12+, Docker Engine with Compose, OpenSSL, curl,
Skopeo and passwordless sudo. Docker access and privileged systemd
containers are required. Local builds also need the
[repository toolchain](../../CONTRIBUTING.md#set-up-the-tools), musl-tools,
binutils, CMake, pkg-config and Skopeo.

Build the local release output from the repository root, then run the suite:

```bash
export RELEASE_TARGET="$(uname -m)-unknown-linux-musl"
moon run services/daemon:release-build apps/cli:release-build
moon run services/daemon:release-package apps/cli:release-package
moon run deploy:image-build
moon run tests/deploy:local-files
moon run tests/deploy:deploy
```

The direct equivalent of the last step is `python3 -B tests/deploy/run.py`.
The suite reads the native archives, deployment bundle and `SHA256SUMS` from
`target/release-archives/<target>/`, and the compressed Docker-format image
and recorded digest from `target/release-images/<target>/`. `local-files`
prepares the deployment bundle and hashes the archives present. The suite
generates its own authority, signed server certificates, `deploy.lorebay.test`
domain, 48-person pool and `server-admin` user per run.

Allow time for image builds and transfers larger than 1 GiB. Every run has
its own `lorebay-deploy-` prefix for containers, networks, images, process
files under `/tmp/<user>/lorebay/` and data under `/srv/`. Only nginx
publishes a random port on `127.0.0.1`; clients use private networks. The
command reports checks, total duration and a cleanup listing. `finally`
removes owned resources; existing images stay untouched. Failures stop the
checks and exit nonzero. SIGINT/SIGTERM trigger cleanup. After a crash or
SIGKILL, remove resources identified by the printed prefix; never prune
Docker globally.

Output and diagnostics are redacted. Raw container, service and Compose logs
and suite files are scanned for the generated password.

Harness acceptance stays manual, once per method: install the same release's
skill in fresh Claude Code and Codex profiles, trust the supplied authority,
and authorize through the browser. Give each a natural work request without
naming Lorebay; verify a task, plan/checkpoints, a file, a Knowledge read,
a request and a result. Inspect/download the output with the CLI, decide
the requests, list agent sign-ins, disconnect one and verify refusal. Record
credential-free transcripts, then remove those profiles.

## Docs

See the [testing levels](../../playbook/topics/testing.md).
