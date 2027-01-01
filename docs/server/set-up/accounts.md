# People and sign-in administration

`lorebayd` supports two sources of accounts: database accounts (the default)
and a YAML or JSON users file. Both support password and device-code sign-in;
outside OIDC issuers can also be configured through `identity.issuers`.

## Users file

Set `users_file` in `lorebayd` configuration to load credentials from a YAML
list or JSON array while the database retains each account, Personal namespace
and username mapping. Each entry allows only `username` and `password_hash`,
and the file must contain at least one entry. Setting `users_file` requires
`org.bootstrap = true` and disables sign-up, password changes, email changes,
recovery and API/web account deletion (`person.users_file`).

Generate each hash from standard input (`hash-password` removes one trailing
line ending and accepts no password argument):

```bash
lorebayd hash-password < /path/to/password.txt
```
```yaml
- username: alice
  password_hash: '$argon2id$v=19$m=19456,t=2,p=1$...'
```

- All hashes in a file must use the same Argon2 parameters.
- Edit the file and restart `lorebayd` to apply changes.
- Never recycle a username for a different person.
- Removing a username keeps its account, Personal namespace and mapping, ends
  org-scoped credentials, stops the account (blocking its Personal agent and
  ending browser sessions), drops space memberships and can cancel open work.
- Re-adding a username restores the account ID, resets join time, clears the
  stop (so a still-valid Personal agent sign-in can work again), sets `admin`
  if listed in `server_admins` (else `member`), and restores no space roles.
- To end agent access, disconnect agents in each namespace.

## Usernames

Usernames must be unique and use 1 to 63 lowercase ASCII letters, digits or
hyphens, starting and ending with a letter or digit. The server refuses one-
and two-character names, words on the reserved list
([reserved.rs](../../../libs/rust/types/src/reserved.rs)), the org's slug
(`org.slug`, default `team`), any current or retained namespace slug, and new
UUID-shaped usernames (an existing account with one keeps working).

## Server admins, resets and reach

`server_admins` (JSON config only) lists `{"name", "username"}` entries, each
username once. Unless `org.bootstrap` is off, `lorebayd` requires at least one
entry; when `users_file` is set, every listed username must exist in the file.

- Each start joins or promotes listed accounts as org admins and demotes no
  one. A listed Server admin cannot be demoted or removed.
- On database accounts, startup creates missing accounts (refusing a taken
  username) and prints a one-time setup link for each admin without a password
  or live link; skipped for `users_file`, `resets` removes their password, ends
  browser sessions, CLI sign-ins and approved device requests (agents stay
  connected), and issues a new link once (removing the name forgets the reset).
- Every org admin holds `takes_ownerless = first`; while `reach` is `true`
  (default `false`), every org admin also holds reach into every space.

## Sign-up policy and allowlist

`identity.sign_up` governs sign-up requests (existing accounts always sign in
without consulting it):

| Mode | Sign-up requests allowed |
| --- | --- |
| `open` | Anyone |
| `invite_only` (default) | Org invitation setup link or `invite_org_person` |
| `allowlist` | Org invitation setup link, `invite_org_person` or allowlisted email |
| `closed` | None |

Even with `closed`, an org admin can provision an unfinished database account
for an available username with `lorebay person add 'Lee Park' --username lee`.
Self-sign-up, confirmation, recovery and email changes require a notifier for
Security email (`notifier.security_from` and credentials); without it, sign-up
requires an org invitation link. `invite_org_person` supplies the separate
admin-invitation allowance outside the built-in sign-up request.

Manage the allowlist with `lorebayd allowlist` (addresses are trimmed,
lowercased and stored as keyed hashes using `identity.hash_key`):

```bash
lorebayd allowlist add you@lorebay.example.com --config /etc/lorebay/lorebayd.json
lorebayd allowlist remove you@lorebay.example.com --config /etc/lorebay/lorebayd.json
```

## Adding people and resetting sign-ins

Onboard a person into an org directly as an org admin:

```bash
lorebay person add 'Lee Park' --username lee
```
`POST /v1/namespaces/{namespace}/people` accepts either a direct add (`name`,
optionally `id` or `username`, no `setup_link`) or acceptance of an existing
org invitation link (`setup_link` and `revision`, optional `code` and `spaces`);
it rejects role, email and space-offer fields on direct adds. A CLI direct add
already adds the person and returns an account link once only when it creates
an account or brings back a stopped former member who never signed in and has
no password or linked sign-in: tell them to open it and set a password (using
that code on `POST /v1/me/account` returns `sign_up.not_allowed`, and the
people endpoint rejects account links). Setup links default to
`sign_in.setup_link` (`72h`, capped at `sign_in.advanced.links.longest_setup`,
`30d`); confirm codes work once for the requesting account within
`sign_in.advanced.links.confirm` (`24h`), only while the invitation lives.

**Resetting an existing person's sign-in (destructive):**
```bash
lorebay server setup-link <person-id>
```

After browser confirmation, this posts an empty body to
`POST /v1/server/accounts/{account}/setup-links`, deletes the person's
existing password, ends browser sessions, CLI sign-ins and approved device
requests, and prints a setup link. Agents stay connected. Do not use this
command to invite someone.

## Bot check

`bot_check.provider` defaults to `none` (no keys required; verification
skipped). When set to `turnstile` or `hcaptcha`, both `site_key` and
`secret_key` are required (invalid settings disable checks), and tokens
(<=`4096` bytes) are checked on **password sign-in**, **sign-up** and
**recovery-link requests**; confirmation resends, email-confirmation exchanges
and recovery-code exchanges do not verify a token. Upstream calls use
`sign_in.advanced.provider.timeout` (`5s`) and cap replies at
`sign_in.advanced.provider.reply` (`16KiB`).

## Roles and outside OIDC issuers

Org roles are `admin` and `member` (Personal namespaces have none). Space
roles are `owner`, `admin`, `contributor` and `viewer`, bounded by
`space_role_cap`; an agent's space role is capped by its sponsor's role.

Each entry in `identity.issuers` requires `issuer` (HTTPS or loopback HTTP, no
query string), `jwks_uri` (HTTPS or loopback HTTP) and a nonempty `audience`
matching the token's `aud` claim (not required to be a URL):

| Setting | Default | Notes |
| --- | --- | --- |
| `claims.session`, `claims.amr` | `sid`, `amr` | Session ID and authentication-method claims |
| `claims.name`, `claims.username` | `["name"]`, `["preferred_username"]` | Suggest a new account's names only |
| `emails_verified` | `false` | Set `true` only when tokens without the claim always carry a currently verified address |
| `claims.fresh_methods` | `[]` | First-factor method names (<=64 bytes; internal/MFA names refused) |
| `claims.fresh_auth_time` | `false` | Requires `fresh_methods`; attests `auth_time` is sign-in time |
| `claims.fresh_provider_round_trip` | `false` | Attests round trips may reuse an open issuer session |
| `claims.fresh_without_auth_time` | `false` | Requires `fresh_methods`; conflicts with `fresh_auth_time` |
