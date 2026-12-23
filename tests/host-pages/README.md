# @lorebay/host-pages

A minimal Next.js host for browser checks of `@lorebay/web` page and surface
contracts. Registered pages and one handler reuse the shared layouts,
session adapter, navigation, role picker, live stream and messages, with one of
its own.

## Usage

Run from the repository root:

```bash
moon run tests/host-pages:format tests/host-pages:lint tests/host-pages:typecheck
moon run tests/host-pages:build
moon run tests/e2e:host-pages
```

`moon run tests/e2e:host-pages` builds this host first. The journey harness
copies `.next/static` into the standalone build once per run. For each fixture
variant it starts an owned HTTP backend and the build's `server.js` before
worker discovery, and stops both after the worker. Cases share that startup and
use separate browser sessions. The backend supplies the fixture's discovery,
account, namespace, endpoint and live-stream answers.

## Configuration

| Variable | Default | Meaning |
| --- | --- | --- |
| `WEB__FIXTURE__VARIANT` | `rail` | `rail`, `any`, `signed_out`, `permission`, `mode`, `space_mode`, `settings`, `second-step`, `hosted` or `static`; selected by the journey worker |

The harness supplies the shared [web configuration](../../libs/ts/web/README.md#configuration)
with owned loopback addresses and a fresh Server Action key. Builds read no
runtime configuration.
