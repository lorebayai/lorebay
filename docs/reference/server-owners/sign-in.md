# Sign-in

**Applies to:** Self-hosted only.

Each key with its default, allowed values and meaning. To set a `lorebayd` key,
edit `lorebayd.json` or set its `LOREBAY__` variable (nested keys use `__`), then
restart `lorebayd`. [Change settings](../../server/set-up/settings.md) finds a key
by name or word. For the loading order, see [All settings](configuration.md).

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `sign_in.browser_idle` | `400d` | `1h` to `400d` | Browser sign-ins end after going unused this long. |
| `sign_in.cli_idle` | `90d` | `2s` to `3650d` | CLI sign-ins end after going unused this long. |
| `sign_in.fresh_for` | `1h` | `0s` to `3650d` | Maximum age of a qualifying browser sign-in or password confirmation for actions that ask for proof, including step-up approvals. At `0s`, each action requires its own proof. |
| `sign_in.password_min_length` | `12` | `8` to `64` | Fewest characters accepted in a new password. |
| `sign_in.setup_link` | `72h` | `1s` to `365d` | How long an invitation or password reset link works by default. |
| `sign_in.advanced.approve_cli_within` | `12h` | `1m` to `30d` | Maximum age of a qualifying browser sign-in that can read or decide a CLI device request. |
| `sign_in.advanced.access_token` | `15m` | `1s` to `24h`, whole seconds, below `browser_idle`, `cli_idle` and `agents.disconnect_unused_after` | Access token lifetime (unset: smaller of `15m` and half the shortest unused limit). |
| `sign_in.advanced.refresh_reuse` | `10s` | `0s` to `60s` | Grace period during which a replaced refresh token is still accepted. |
| `sign_in.advanced.password_max_length` | `128` | `64` to `1024` | Most characters accepted in a password. |
| `sign_in.advanced.authorization_code` | `5m` | `30s` to `10m` | How long an OAuth authorization code works. |
| `sign_in.advanced.step` | `10m` | `1m` to `1h`, whole seconds | How long a fresh sign-in challenge, consent hand-off or step-up hand-off works. |
| `sign_in.advanced.first_sign_in` | `24h` | `1h` to `30d`, at most `history.advanced.ended_sessions` | Oldest hosted sign-in accepted at its first use. |
| `sign_in.advanced.operator_wait` | `7d` | `7d` to `90d` | How long an operator account close waits after its notice is accepted. |
| `sign_in.advanced.password_tries.per_address` | `5` | `1` to `100` | Failed password attempts per client address before waiting. |
| `sign_in.advanced.password_tries.per_name` | `10` | `1` to `100` | Failed password attempts per username before waiting. |
| `sign_in.advanced.password_tries.within` | `15m` | `1m` to `24h` | Window over which failed password attempts are counted. |
| `sign_in.advanced.password_tries.first_wait` | `1s` | `1s` to `10s` | Initial backoff delay after exceeding password tries. |
| `sign_in.advanced.password_tries.longest_wait` | `15m` | `10s` to `24h` | Longest backoff delay for a client address. |
| `sign_in.advanced.password_tries.longest_wait_per_name` | `1m` | `10s` to `1h` | Longest backoff delay for a username. |
| `sign_in.advanced.password_hash.memory` | `19MiB` | `19MiB` to `1GiB`, whole KiB | Argon2id memory cost per password check (until an account next signs in, its old hash still takes its old memory, so lowering this can let checks pass `2GiB`). |
| `sign_in.advanced.password_hash.rounds` | `2` | `2` to `10` | Argon2id iteration count per password check. |
| `sign_in.advanced.password_hash.checks_at_once` | one per core, capped to fit 2GiB | `1` to `256`, within `2GiB` total memory | Concurrent Argon2id password checks allowed at once. |
| `sign_in.advanced.links.longest_setup` | `30d` | `1d` to `365d`, at least `sign_in.setup_link` | Maximum lifetime allowed when creating a setup link (unset: larger of `30d` and `sign_in.setup_link`). |
| `sign_in.advanced.links.setup_spaces` | `20` | `1` to `100` | Most spaces a single setup link can name. |
| `sign_in.advanced.links.confirm` | `24h` | `5m` to `7d` | How long an email confirmation link works. |
| `sign_in.advanced.links.email_change` | `24h` | `5m` to `7d` | How long an email change link works. |
| `sign_in.advanced.links.recovery` | `1h` | `5m` to `24h` | How long a password recovery link works. |
| `sign_in.advanced.links.tries_per_hour` | `10` | `1` to `10000` | Sign-ups, recovery requests, confirm-link requests and per-account email changes per hour. |
| `sign_in.advanced.links.emails_per_address_per_day` | `10` | `1` to `10000` | Emails sent in a day to one typed address. |
| `sign_in.advanced.device.code` | `10m` | `2s` to `1h`, whole seconds | How long a device sign-in code works. |
| `sign_in.advanced.device.poll` | `5s` | `1s` to `1m`, whole seconds, below `code` | Initial device polling interval (unset: smaller of `5s` and half of `code`). |
| `sign_in.advanced.device.starts_per_minute` | `10` | `1` to `10000` | Device-code starts per client address per minute (both shipped installs set `1000` behind nginx). |
| `sign_in.advanced.device.wrong_codes_per_minute` | `10` | `1` to `100` | Wrong device codes accepted per client address per minute. |
| `sign_in.advanced.registration.per_hour` | `200` | `1` to `10000` | Dynamic OAuth client registrations (and invalid attempts) per client address per hour. |
| `sign_in.advanced.registration.redirect_uris` | `4` | `1` to `50` | Maximum redirect URIs allowed for one OAuth client. |
| `sign_in.advanced.registration.redirect_uri_length` | `2KiB` | `256B` to `8KiB` | Maximum byte length of a client redirect URI. |
| `sign_in.advanced.registration.name_length` | `256B` | `64B` to `1KiB` | Maximum byte length of a registered client name. |
| `sign_in.advanced.app_document.size` | `5KiB` | `1KiB` to `64KiB` | Maximum size of a fetched client metadata document. |
| `sign_in.advanced.app_document.address_length` | `512B` | `128B` to `2KiB` | Maximum byte length of a client metadata document URL. |
| `sign_in.advanced.app_document.timeout` | `5s` | `1s` to `30s` | Timeout for one fetch of a client metadata document. |
| `sign_in.advanced.app_document.fresh_for` | `5m` | `1m` to `24h` | How long a fetched client metadata document is reused without refetching. |
| `sign_in.advanced.app_document.keep_for` | `24h` | `fresh_for` to `7d` | Longest time a stored client metadata document may still serve (unset: larger of `24h` and `fresh_for`). |
| `sign_in.advanced.app_document.rest_after_failure` | `1m` | `1s` to `1h` | Delay after a failed metadata fetch before trying again. |
| `sign_in.advanced.app_document.reads_at_once` | `8` | `1` to `100` | Concurrent client metadata document fetches allowed at once. |
| `sign_in.advanced.app_document.busy_wait` | `1m` | `1s` to `1h` | `Retry-After` wait asked for when metadata document fetches are busy. |
| `sign_in.advanced.app_document.reads_per_account` | `10` | `1` to `10000` | Metadata document fetches per account within `reads_within`. |
| `sign_in.advanced.app_document.reads_per_host` | `100` | `1` to `10000` | Metadata document fetches per host within `reads_within`. |
| `sign_in.advanced.app_document.reads_within` | `1h` | `1m` to `24h` | Window over which metadata document read limits apply. |
| `sign_in.advanced.provider.timeout` | `5s` | `1s` to `30s` | Timeout for one call to an OIDC or bot-check provider. |
| `sign_in.advanced.provider.keys_wait` | `30s` | `1s` to `10m` | Minimum wait between refreshes of an issuer's JWKS keys. |
| `sign_in.advanced.provider.reply` | `16KiB` | `4KiB` to `1MiB` | Maximum response size read from a bot-check provider. |
| `sign_in.advanced.clock.skew` | `1m` | `0s` to `5m`, whole seconds | Clock skew tolerated on external issuer tokens. |
| `sign_in.advanced.clock.step_skew` | `5s` | `0s` to `60s`, whole seconds | How far a fresh sign-in timestamp may precede its challenge. |
| `identity.hash_key` | Required | `64` lowercase hex characters | Shared HMAC key for token and email hashes; must match across processes. |
| `identity.sign_up` | `invite_only` | `open`, `invite_only`, `allowlist`, `closed` | Who may create an account without an existing invite. |
| `identity.client_metadata_documents` | `true` | `true` or `false` | Allows OAuth apps to use an HTTPS client metadata document URL as their client ID. |
| `identity.token_name_length` | `64` | `1` to `64` | Maximum personal token name length in bytes. |
| `identity.issuers[].issuer` | Required when listed | Unique HTTPS or loopback HTTP URL without query or fragment | Exact `iss` claim accepted from an external OIDC issuer. |
| `identity.issuers[].jwks_uri` | Required when listed | HTTPS or loopback HTTP URL | JWKS endpoint URL for verifying the issuer's signing keys. |
| `identity.issuers[].audience` | Required when listed | Nonempty string | Required `aud` claim on tokens from this issuer. |
| `identity.issuers[].emails_verified` | `false` | `true` or `false` | Treats `email` as verified when the token omits `email_verified` (a vouched address can open an existing account before sign-up policy runs; see [outside OIDC issuers](../../server/set-up/accounts.md#roles-and-outside-oidc-issuers)). |
| `identity.issuers[].claims.session` | `sid` | Nonempty claim name | Token claim holding the external session identifier. |
| `identity.issuers[].claims.amr` | `amr` | Nonempty claim name | Token claim holding authentication method references. |
| `identity.issuers[].claims.fresh_methods` | `[]` | Array of qualifying method names (`1` to `64` bytes) | First-factor authentication methods accepted for fresh sign-in proof. |
| `identity.issuers[].claims.fresh_auth_time` | `false` | `true` or `false` | Attests that `auth_time` reflects fresh sign-in time for string methods. |
| `identity.issuers[].claims.fresh_provider_round_trip` | `false` | `true` or `false` | Attests acceptance of provider round trips that may reuse an open session (while off, list only methods that require fresh credential entry). |
| `identity.issuers[].claims.fresh_without_auth_time` | `false` | `true` or `false` | Uses timed `amr` entries alone without `auth_time` (the timestamp must reflect the sign-in and stay fixed on refresh; requires `fresh_methods`, forbids `fresh_auth_time`). |
| `identity.issuers[].claims.name` | `["name"]` | Nonempty JSON path segments | Claim path used to suggest a new account's display name. |
| `identity.issuers[].claims.username` | `["preferred_username"]` | Nonempty JSON path segments | Claim path used to suggest a new account's username. |
| `bot_check.provider` | `none` | `none`, `turnstile`, `hcaptcha` | Challenge provider enforced on password sign-in, sign-up and recovery-link requests (invalid settings log an error and disable bot checks). |
| `bot_check.site_key` | unset | Nonempty site key | Public challenge widget site key (required for `turnstile` and `hcaptcha`). |
| `bot_check.secret_key` | unset | Nonempty secret key | Server verification secret for the configured bot-check provider. |
