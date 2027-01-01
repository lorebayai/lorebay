# Native deployment

Install one Lorebay server on `x86_64` Debian 12 or Ubuntu 26.04 with systemd as
PID 1. User-facing installation steps live in
[Install without Docker](../../docs/server/internals/install-without-docker.md).

## Usage

Run `install.py install` or `install.py uninstall` as root (`--archives` reuses
local `lorebayd-x86_64-unknown-linux-musl.tar.gz`,
`lorebay-web-x86_64-unknown-linux-gnu.tar.gz`, and `SHA256SUMS`; `--release-url`
picks an HTTPS mirror). Repeats with identical inputs do nothing; changes fail.
Restart `lorebay-web` after patching Node.js.

Contributor notes on host invariants:

- Data path must be an empty root-owned directory or missing path on a writable
  local filesystem outside `/tmp` and `/var/tmp`; `install.py` sets
  `lorebay:lorebay` `0700` (database `0600`).
- Users file and ancestors must be root-owned and not group/other-writable; it
  passes via systemd `LoadCredential=`.
- nginx must include `/etc/nginx/conf.d/*.conf`; without an explicit `443`
  `default_server`, the installer adds a rejecting default.
- Uninstall keeps nginx, transfers kept data to root, removes `lorebay`, and
  reloads running nginx.

## Configuration

| Setting | Description |
| --- | --- |
| Paths and install arguments | Paths must be absolute (`[A-Za-z0-9_./-]`). Required: `--domain` (lowercase DNS), `--users`, `--certificate`, `--key`, `--data`, `--admin`; `--org-slug`/`--org-name` default to [`team`/`Our organization`](../../docs/reference/server-owners/configuration.md#org-and-people). Loopback ports `8080`–`8083` must be free. |
| Configuration files | `/etc/lorebay/lorebayd.json` (`root:lorebay`, `0640`) and `/etc/lorebay/web.env` (`root:root`, `0600`) hold addresses and keys (`previews.grant_key`). |
| nginx policy | Trusts `127.0.0.1`, sets `limit_conn lorebay_connections 640;` (existing installs at `200` stay untouched until updated), `9m` upload parts, `11m` general limit. [All keys](../../docs/reference/server-owners/configuration.md). |
