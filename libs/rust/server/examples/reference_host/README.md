# Reference host

A runnable host built through the public OSS crate APIs. It uses the fake
hosted identity adapter, creates independent orgs and adds people as an org
admin, and refuses writes to spaces whose names start with `Frozen `. It wraps
the configured sign-up policy to refuse new addresses that start with `held-`.
Use it as an example of composing a host and running the shared isolation
sweep against an executable. It registers the Approval kind `ref.vendor_check`
with an allowing check and an empty effect.
Its `ServerWords` entries supply English for five `ServerWordPlace` places
covering request waiting, first-space steps, no-space guidance, the Inbox
link and guidance for bringing back a sponsor. Its three `PersonWordPlace`
entries supply catalog messages for the account join prompt, connector note
and sponsor-only agent controls.

## Usage

```bash
cargo build --locked -p lorebay-server --example reference_host
cargo run --locked -p lorebay-server --example reference_host -- --config server.json serve
cargo test --locked -p lorebay-server --test api reference_host::
```

Start an identity provider implementing the fake adapter's `/accounts/*`
protocol and a JWKS endpoint before the host. The API tests provide one.
The adapter binds at startup, including restarts. The host adds no web pages;
run `@lorebay/app` separately and configure
`web_process_url` to forward unmatched Public web requests to it.

`POST <api base>/v1/ref/orgs` takes `name` and `slug` and creates an org with
the signed-in person as admin. `POST <api base>/v1/ref/orgs/{org}/people`
takes `username` and `name`, provisions a hosted account with the verified
address `<username>@lorebay.example.com`, and adds it to the org as a member.
New invitations use `/accounts/create`, giving each attempt its own provider
identity; concurrent losing attempts delete only their own subject.
Existing verified-email accounts join or rejoin in every sign-up mode without
provider writes. New accounts require locked admin approval; default
`invite_only` and `allowlist` accept that invitation without creating setup
links. `closed` returns `403 sign_up.not_allowed` before provisioning. Account
and membership commit together after provider provisioning outside transactions.
A concurrent refusal attempts provider deletion; cleanup failure is logged and
preserves the original error. The provider's sign-in links to that account by
verified email.
`GET <api base>/v1/ref/namespaces/{namespace}/facts` returns the tenant kind, the signed-in person's own account links, membership and address verification state.
`GET <api base>/v1/ref/namespaces/{namespace}/deletion-preview` gives an org admin the counts and host rules for deletion.
`DELETE <api base>/v1/ref/namespaces/{namespace}` takes `confirm_slug` and `Idempotency-Key` and requires a fresh admin sign-in. An identical retry returns the committed result even after the namespace address stops resolving.
The Host documents its operations with `.openapi(routes::openapi())`.
Internal `POST /v1/ref/vendor-keys` demonstrates a keyed write with a recent browser sign-in. Send `Idempotency-Key` and a `label` of 1–100 characters. A committed retry returns the same result ID.
CLI device credentials can call these Public routes; agents receive
`caller.person_only`. Adding people requires an active admin, refuses
Personal namespaces, and returns `ref.already_member` for active duplicates.

## Configuration

JSON (`--config`), dotenv (`--dotenv`) and process environment override
serde defaults in that order. Environment keys use `LOREBAY_REF__` followed
by double-underscore-separated sections, such as
`LOREBAY_REF__ORG__BOOTSTRAP=false`.

| Key | Requirement |
| --- | --- |
| `database_url` | File-backed SQLite or Postgres URL |
| `data_directory` | Private directory for keys and local file storage |
| `listen_address` | Public listener; defaults to [`127.0.0.1:8080`](../../../../../docs/reference/server-owners/configuration.md#database-and-processes) |
| `internal_listen_address` | Required Internal listener |
| `render_listen_address` | Required Render listener for the default combined roles |
| `org.bootstrap` | Must be `false` |
| `identity.hash_key` | Required 64-character lowercase hex secret |
| `identity.sign_up` | Defaults to [`invite_only`](../../../../../docs/reference/server-owners/configuration.md#identity-and-bot-check); use `open` for the first hosted account, or `allowlist` with the `allowlist add` command |
| `identity.issuers` | Nonempty list with `issuer`, `jwks_uri` and `audience`; the first issuer is also the adapter provider URL |
| `bases.web`, `bases.api`, `bases.mcp` | Reachable canonical public bases; API and MCP default to the web origin plus [`/api` and `/mcp`](../../../../../docs/reference/server-owners/configuration.md#bases-and-pages) |
| `web_process_url` | Origin of the separately running `@lorebay/app` |

See the [server configuration](../../README.md#configuration) for shared keys.
