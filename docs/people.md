# People and sign-in administration

`lorebayd` supports two sources of accounts: database accounts (the default)
and a YAML or JSON users file. Both support password and device-code sign-in;
outside OIDC issuers can also be configured through `identity.issuers`.

## Users file

Set `users_file` in `lorebayd` configuration to load accounts from a YAML list
or JSON array instead of creating accounts in the database. Each entry allows
only `username` and `password_hash`, and the file must contain at least one
entry. Setting `users_file` requires `org.bootstrap = true` and disables
sign-up, password changes, email changes, recovery and API/web account
deletion (`person.users_file`).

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
- Removing a username keeps its account, Personal namespace and link while
  ending its credentials and org membership. Re-adding it restores the same
  account ID, resets join time, sets `admin` if listed in `server_admins` (else
  `member`), and restores no space roles.
- Changing a hash does not end existing browser or agent sign-ins. To end
  them, remove the username, restart, add it back and restart.

## Usernames

Usernames must be unique and use 1 to 63 lowercase ASCII letters, digits or
hyphens, starting and ending with a letter or digit. The server refuses:

- One- and two-character names and words on the reserved list
  ([reserved.rs](../libs/rust/types/src/reserved.rs)).
- The org's slug (`org.slug`, default `team`) or any current or retained
  namespace slug.
- New usernames with the shape of an ID (a UUID). An existing account with
  one keeps working.

## Server admins, resets and reach

`server_admins` (JSON config only) lists `{"name", "username"}` entries, each
username once. Unless `org.bootstrap` is off, `lorebayd` requires at least one
entry; when `users_file` is set, every listed username must exist in the file.

- Each start joins or promotes listed accounts as org admins and demotes no
  one. A listed Server admin cannot be demoted or removed.
- On database accounts, startup creates missing accounts (refusing a username
  held by another account) and prints a one-time setup link on standard output
  for each admin who has no password and no live link.
- Adding a username to `resets` deletes that admin's password, ends every
  sign-in and issues a new setup link once. Removing the name from `resets`
  forgets that reset so listing it again resets once more.
- Every org admin (and no one else) holds `takes_ownerless = first`. While
  `reach` is `true` (default `false`), every org admin also holds reach into
  every space.

## Sign-up policy and allowlist

`identity.sign_up` controls who may create a new database account (existing
accounts always sign in without consulting it):

| Mode | New accounts allowed |
| --- | --- |
| `open` | Anyone |
| `invite_only` (default) | Live setup link or active org admin invitation |
| `allowlist` | Setup link, org admin invitation or allowlisted email |
| `closed` | None |

Self-sign-up, confirmation links, recovery links and email changes require a
notifier configured for Security email (`notifier.security_from` and delivery
credentials). Without it, sign-up requires a setup link.

Manage the allowlist with `lorebayd allowlist`. Addresses are trimmed,
lowercased and stored only as keyed hashes using `identity.hash_key`:

```bash
lorebayd allowlist add you@lorebay.example.com --config /etc/lorebay/lorebayd.json
lorebayd allowlist remove you@lorebay.example.com --config /etc/lorebay/lorebayd.json
```

## Setup links

Org admins issue setup links via `POST /v1/namespaces/{namespace}/people` or
`lorebay server setup-link <person-id>` with a role, optional email and
optional space offers (at most `sign_in.advanced.links.setup_spaces`, default
`20`).

- Default lifetime is `sign_in.setup_link` (`72h`), capped at
  `sign_in.advanced.links.longest_setup` (`30d`).
- A link's code is returned only when created; replaced codes return
  `setup_link.ended`.
- Confirm codes work once for that account within
  `sign_in.advanced.links.confirm` (`24h`) while the setup link remains live.

## Bot check

`bot_check.provider` accepts `none` (default), `turnstile` or `hcaptcha`. Both
providers require `bot_check.site_key` and `bot_check.secret_key`; invalid
settings are logged and disable bot checks.

The server checks tokens (at most `4096` bytes) on signed-out sign-up,
confirmation and recovery handoffs. Upstream calls use
`sign_in.advanced.provider.timeout` (`5s`) and cap replies at
`sign_in.advanced.provider.reply` (`16KiB`).

## Roles

- **Org roles:** `admin` and `member` (Personal namespaces have no org role).
- **Space roles:** `owner`, `admin`, `contributor` and `viewer`.
- A person's effective role in a space is bounded by their `space_role_cap`.
  An agent's space role is capped by its sponsor's current role.

## Outside OIDC issuers

Each entry in `identity.issuers` takes `issuer`, `jwks_uri` and `audience`
(HTTPS or loopback HTTP), plus:

| Setting | Default | Notes |
| --- | --- | --- |
| `claims.session`, `claims.amr` | `sid`, `amr` | Session ID and authentication-method claims |
| `claims.name`, `claims.username` | `["name"]`, `["preferred_username"]` | Claim paths that suggest a new account's names only |
| `emails_verified` | `false` | Set `true` only when every token without the claim carries a currently verified address across all methods and refreshes |
| `claims.fresh_methods` | `[]` | First-factor method names (<=64 bytes; internal/MFA names refused) |
| `claims.fresh_auth_time` | `false` | Requires `fresh_methods`; attests `auth_time` is the sign-in time |
| `claims.fresh_provider_round_trip` | `false` | Attests round trips may reuse an open issuer session |
| `claims.fresh_without_auth_time` | `false` | Requires `fresh_methods`, conflicts with `fresh_auth_time`; relies on `amr` timestamps |

See [services/daemon/README.md](../services/daemon/README.md#configuration)
and [libs/rust/auth/README.md](../libs/rust/auth/README.md) for the full
settings list.
