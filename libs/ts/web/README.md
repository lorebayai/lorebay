# @lorebay/web

The shared half of every Lorebay web host: page views, the shell, the route
list, the Web API client, the server half that holds the browser session, and
the modules a host's route files re-export. A host wires one `Host` object exported by `@lorebay/web`.
OSS hosts pass `ossSession` and `ossAuth` from `@lorebay/web/server`.

Host pages call `gate(id)` with their own route ID before reading data. An admitted
answer without a viewer renders outside the shell. Settings hosts re-export the
`settings` and `namespace-settings` layouts and wrap signed-in sections and
`LinkNoticeView` notices in `SettingsSection` from `@lorebay/web/shell`.
Views receive `compact`. Account adapters also supply `guardChange`. After a successful shell read,
render `DrawnNamespace` from `@lorebay/web/server` with the resolved namespace ID and request address.
Page metadata joins shared matching, navigation, named search and refresh hints. Handlers stay outside the page table.
`HostContext.surfaces` retains every released name, and endpoints accept host surface names.
A role's optional `surface` controls its choices. A held role keeps its label when unavailable.
`Slots.pageBanner` renders above signed-in content with a null space and the frame namespace (null in personal Settings and standalone start).
Signed-in page redirects keep repeated query pairs within the web base, except destination-owned names and consumed controls.

## Usage

Run from the repository root:

```bash
moon run libs/ts/web:format libs/ts/web:lint libs/ts/web:typecheck
```

The Storybook development server listens on port 6007. The static build writes
to `storybook-static/`.

```bash
moon run libs/ts/web:storybook
moon run libs/ts/web:build-storybook
```

### Account routes

A host re-exports the account pages and their `generateMetadata` from
`@lorebay/web/next/pages/*`. These pages draw outside the app shell and do
not subscribe to its live stream.

Standalone account and consent pages use `strict-origin` to keep codes out of referrers and preserve native Server Action origin validation. Fresh sign-in refusals redirect with `fresh=1`. The BFF carries a zero-window challenge in the 10-minute HttpOnly `__Host-lorebay-fresh` cookie and clears it after sign-in or sign-out. Host adapters forward it and use `reauthenticate` to ask the issuer for the credential again.

| Address | Page export |
| --- | --- |
| `/sign-in?next=…` | `sign-in` |
| `/sign-in/second-step` | `second-step` |
| `/sign-in/username` | `sign-in-username` |
| `/sign-in/code?code=…` | `cli-code` |
| `/sign-in/setup?code=…` | `setup-link` |
| `/sign-up` | `sign-up` |
| `/forgot-password` | `forgot-password` |
| `/forgot-password/new-password` | `new-password` |
| `/auth/confirm?code=…&kind=…` | `auth-confirm` |
| `/account-deleted` | `account-deleted` |
| `/oauth/authorize` | `consent` |
| `/c/<token>` | `consent-link` |

### Other shared routes

Hosts serve unhandled `src/routes/index.ts` routes with `link-notice` (naming the object or notice signed in; sign-in signed out), and
re-export `/web/me-tab` (`me-tab` handler), `personal-settings-loading`, and `/settings{,/profile,/security,/notifications}` (`@lorebay/web/next/*`).
Hosts re-export `space-link` at `/s/<token>` to open a space's current address
under the signed-in reader's access.

## Configuration

Hosts serving the account pages must set `logging.serverFunctions` to `false`
in their Next.js configuration because development Server Function logs can
include private form state such as the signup receipt. Hosts also set `experimental.validateRSCRequestHeaders` to `false`: the proxy drops `Next-Url` when a page asks for its own address, and Next would otherwise answer each such request with a chain of redirects. This turns off Next's guard for shared caches, so keep every page `private, no-store`. A base path needs nothing more.

| Variable | Meaning |
| --- | --- |
| `WEB__BASES__WEB` | Public base address for web pages. |
| `WEB__BASES__API` | Public base address for the Web API. |
| `WEB__BASES__MCP` | Public base address for the MCP server. |
| `WEB__BASES__PREVIEWS` | Optional preview base address. Previews use the web base when unset. |
| `WEB__API__URL` | Origin of the Internal listener, with no path, query or credentials. |
| `WEB__PROXY__TRUSTED_HOPS` | Number of entries trusted proxies append to `X-Forwarded-For`. Set `1` behind the Public listener's web proxy, which supplies one client address, or for direct local development. Set `0` to skip address forwarding. |
| `NEXT_SERVER_ACTIONS_ENCRYPTION_KEY` | Key for Next.js Server Action IDs and closures, shared by every instance. |

## Invariants

`/auth/confirm` accepts `kind` `sign_up`, `sign_in`, `recovery` and `email_change`. Issuers, including host adapters that normalize an account store's links, supply `code` and its purpose as `kind`. Only Confirm sends the code to the adapter, and the account store validates it for that purpose.

Where discovery names a `bot_check`, every sign-up sends the challenge's token as `botCheck`, on `handOffSignUp` and on `signIn` for an email link or a provider. The page only checks that it is there; the adapter verifies it before it sends a link or starts the provider. An email link or a provider on the sign-in page carries no token.

Where sign-up is `hosted`, the form sends the email address alone, and the confirm page takes the name and password, printing `Host.passwordRule`. What an adapter must do is on the members of `WebAuth` in [src/server/auth.ts](src/server/auth.ts).

When account creation returns a session, `handOffSignUp` sets its cookies and continues to the return path.
When it sends a link, it answers `check_email` at the form's own address with an opaque `signUp` receipt.
`run` returns Core's `sign_up`, kept out of addresses, logs and cookies. Change it passes the receipt back
as `replaces`; both account pages' Send it again calls `resendConfirmation`, whose `email` is unverified: the adapter matches it to the receipt or the sign-in proof, and paces it. It bounds its calls in time.
