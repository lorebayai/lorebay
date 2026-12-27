# @lorebay/web

The shared half of every Lorebay web host: page views, the shell, the route
list, the Web API client, the server half that holds the browser session, and
the modules a host's route files re-export. A host wires one `Host` object exported by `@lorebay/web`. OSS hosts pass `ossSession` and `ossAuth` from `@lorebay/web/server`.

Host pages call `gate(id)` with their own route ID before reading data. An admitted answer without a viewer renders outside the shell. Settings hosts re-export the `settings` and `namespace-settings` layouts and wrap signed-in sections and `LinkNoticeView` notices in `SettingsSection` from `@lorebay/web/shell`. Views receive `compact`. Account adapters also supply `guardChange`. After a successful shell read, render `DrawnNamespace` from `@lorebay/web/server` with the resolved namespace ID and request address. Page metadata joins shared matching, navigation, named search and refresh hints. Handlers stay outside the page table. `HostContext.surfaces` retains every released name, and endpoints accept host surface names. A role's optional `surface` controls its choices. A held role keeps its label when unavailable. `Slots.pageBanner` renders above signed-in content with a null space and the frame namespace (null in personal Settings and standalone start). Signed-in page redirects keep repeated query pairs within the web base, except destination-owned names and consumed controls. A page that ends the namespace it shows calls `useFrameLeave()` from `@lorebay/web/shell` before the change to hold the frame's move while it finishes, and calls the returned function when the change is refused or fails; outside a frame it does nothing. Before moving to another namespace after ending it, a host's action can call `announceDeleted` from `@lorebay/web/server` so the landing page shows the deletion notice once.

## Usage (from the repository root)

```bash
moon run libs/ts/web:format libs/ts/web:lint libs/ts/web:typecheck
moon run libs/ts/web:storybook        # development server on port 6007
moon run libs/ts/web:build-storybook  # static build in storybook-static/
```

### Account routes

A host re-exports the account pages and their `generateMetadata` from `@lorebay/web/next/pages/*`. These pages draw outside the app shell and do not subscribe to its live stream.

Standalone account and consent pages use `strict-origin` to keep codes out of referrers and preserve native Server Action origin validation. Fresh sign-in refusals redirect with `fresh=1`. The BFF carries a zero-window challenge in the 10-minute HttpOnly `__Host-lorebay-fresh` cookie and clears it after sign-in or sign-out. Each waiting Settings password change also binds its return key to the outgoing account and start time in a 10-minute HttpOnly `__Host-lorebay-password-resume.<key>` cookie. Host adapters forward the challenge cookie and use `reauthenticate` to ask the issuer for the credential again.

| Address | Page export |
| --- | --- |
| `/sign-in?next=…` | `sign-in` |
| `/sign-in/second-step` | `second-step` (plus `GET /sign-in/second-step/done` from `@lorebay/web/next/handlers/second-step-done`) |
| `/sign-in/username` | `sign-in-username` |
| `/sign-in/download?next=…` | `sign-in-download` |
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

Hosts serve unhandled `src/routes/index.ts` routes with `link-notice` (naming the object or notice signed in; sign-in signed out), and re-export `/web/me-tab` (`me-tab` handler), `/web/sign-out` (`sign-out` handler), `personal-settings-loading`, and `/settings{,/appearance,/profile,/security,/notifications,/export}` (`@lorebay/web/next/*`). Place `appearance/page.tsx` directly under `settings/` and the Settings `loading.tsx` inside `settings/(sections)/` so the native form works without scripts. Put the Notifications page in that group, with `settings-notifications-loading` at `settings/(sections)/notifications/loading.tsx` (providing its own `web.catchUp` messages). Re-export Appearance's page and `generateMetadata` from `@lorebay/web/next/pages/settings-appearance`. A host without its own org export page mounts `@lorebay/web/next/pages/namespace-export` at `/[namespace]/settings/export` and adds `namespaceExportRoute` and `namespaceExportNavItems` from `@lorebay/web/server`. Hosts re-export `space-link` at `/s/<token>` to open a space's current address under the signed-in reader's access.

## Configuration

Hosts serving the account pages must set `logging.serverFunctions` to `false` in their Next.js configuration because development Server Function logs can include private form state such as the signup receipt. Hosts also set `experimental.validateRSCRequestHeaders` to `false`: the proxy drops `Next-Url` when a page asks for its own address, and Next would otherwise answer each such request with a chain of redirects. This turns off Next's guard for shared caches, so keep every page `private, no-store`. A base path needs nothing more.

Hosts alias `next-intl/config` to `@lorebay/web/next/request-config` under `turbopack.resolveAlias`. A Host lists the languages it words in `locales`, its own messages in `messages`, and its own `WEB__` environment schema in `Host.environment`, and words `roles`, `passwordRule`, `secondStepCodeRules` and a page's `searchName` in the locale each is given. A Host also re-exports `@lorebay/web/next/instrumentation-client` from `src/instrumentation-client.ts`, which holds the router's page reads until the server answers and tells a live stream when the page's read began. Without it, a connection that drops during a page read ends on the browser's error page, and a stream opened later in a page's life rereads the page once.

| Variable | Meaning |
| --- | --- |
| `WEB__BASES__WEB`, `…__API`, `…__MCP`, `…__PREVIEWS` | Public bases for web pages, Web API, MCP, and optional previews (uses web base when unset). |
| `WEB__API__TIMEOUT`, `WEB__LISTS__*`, `WEB__LIVE__*`, `WEB__FORMS__*` | List sizes, waits and delays; see [Configuration reference](../../../docs/configuration.md#web). Unknown `WEB__` keys stop startup. |
| `WEB__API__URL` | Origin of the Internal listener, with no path, query or credentials. |
| `WEB__API__PASSWORD_TIMEOUT_MS` | How long saving a password waits for the API. Defaults to `15000`. |
| `WEB__PROXY__TRUSTED_HOPS` | Number of entries trusted proxies append to `X-Forwarded-For`. Set `1` behind the Public listener's web proxy, which supplies one client address, or for direct local development. Set `0` to skip address forwarding. |
| `NEXT_SERVER_ACTIONS_ENCRYPTION_KEY` | Key for Next.js Server Action IDs and closures, shared by every instance. |
| `WEB__CONNECT__CHECK_INTERVAL_SECONDS`, `…_DURATION_SECONDS` | How often a page looks for the tool it's connecting, and for how long, at least the interval. Defaults `3` and `900`. |
| `WEB__DELETED_NOTICE__LIFETIME_SECONDS`, `WEB__LANGUAGE_COOKIE__LIFETIME_SECONDS` | Lifetimes for the deletion notice cookie (default `60`) and signed-out language cookie (default `31536000`, max `34560000`). |

## Invariants

`/auth/confirm` accepts four values for `kind`: `sign_up`, `sign_in`, `recovery` and `email_change`. Issuers, including host adapters that normalize links from an account store, supply both `code` and its purpose as `kind`. Only the page's own press sends the code to the adapter: Confirm, or Save password where recovery is `hosted`. The account store validates the code for the stated purpose.

Where discovery names a `bot_check`, every sign-up sends the challenge's token as `botCheck`: on `handOffSignUp`, and on `signIn` for an email link or a provider. The page checks only that a token is there. The adapter verifies it before it sends a link or starts the provider's sign-in. An email link or a provider on the sign-in page carries no token.

Where sign-up is `hosted`, the form sends the email address alone, and the confirm page takes the name and password, printing `Host.passwordRule`. Where recovery is `hosted`, Forgot password sends the address to the adapter, and the link opens the new password form, which prints and checks the same rule. What an adapter must do is on the members of `WebAuth` in [src/server/auth.ts](src/server/auth.ts).

When account creation returns a session, `handOffSignUp` sets its cookies and continues to the return path. When it sends a link, it answers `check_email` at the form's own address with an opaque `signUp` receipt. `run` returns Core's `sign_up`, kept out of addresses, logs and cookies. Change it passes the receipt back as `replaces`; both account pages' Send it again calls `resendConfirmation`, whose `email` is unverified: the adapter matches it to the receipt or the sign-in proof, and paces it. It bounds its calls in time.

### Messages

What people read comes from ICU MessageFormat catalogs, `messages/<locale>/<area>.json` here and in `@lorebay/ui`, for the languages the root `locales.json` lists. Root lint compares each with English, fails on a key that is missing, unused or read outside its area, and limits the compressed size a page is sent.

- A key is `<package>.<area>.<component>.<name>` in camelCase. A file reads only its own package and area’s keys (the table below, where “by name” means the files of `next/pages/`, `next/actions/`, `tables/` and `server/`, and the most specific entry wins), and `brand`, as full literals, with no namespace. Words from another area come through a function its owner exports, which takes the translator.
- The browser gets the base areas on every page: `primitives`, `patterns`, `blocks`, `brand` and `shared` from `@lorebay/ui`, and `shell` from here. A page or layout adds the areas it draws with `withAreas` from `@lorebay/web/next/messages`, a Host's own included. An entry may name its package, such as `"ui.goals"` or `"web.goals"`, to send only that package’s messages; a bare name sends both. A server fallback uses the layout's areas or wraps itself in `withAreas` (as `settings-notifications-loading` does); a direct client error boundary (such as `apps/app/src/app/error.tsx`) uses base or ancestor layout messages. Split an area when pages that don't show its screen are sent more than they draw. Outside production, a missing message throws.
- Components import `useTranslations` from `#translator`; async server components use `getTranslations` from `next-intl/server`.
- Client components print dates, numbers and lists with `useFormats()` from `@lorebay/ui/format`, in the page's language and the person's time zone.
- Server code calls `formats(await getLocale(), await readFrameTimeZone())` instead: on the server, the hook knows no time zone and prints UTC.
- Counts are ICU plurals. Markup and links inside a sentence are tags, filled with `t.rich`. The product name is `{brand}`.
- A person's word sits in `<bdi>`, so a label that holds one is typed `ReactNode`; a plain string such as `aria-label` or `title` wraps it in U+2068 and U+2069.
- A Host gives its catalogs from `Host.messages` under its own top-level key, types them by adding its English to the global `LorebayMessages` interface, lays another language over English with `withEnglish` from `@lorebay/ui/messages`, checks them in its lint with `checkCatalogs` from `@lorebay/web/catalog-check`, and lints its app with `interfaceText` from `@lorebay/ui/eslint`. Its tasks take its `messages/**/*`, the root `locales.json` and `eslint.interface-text.js` as inputs, and it passes `frame.pageNames` to `createPageRoutes` where it lists pages.
- A refused Server Action carries the API's words in `detail`, plus `messageKey` where the web words it; `refusalText` prints either. A page that calls another area's action names that area in `withAreas`.

| Area | Its folders and files under `src/` |
| --- | --- |
| the folder's name | `views/{home,agents,people,account}/`, `views/spaces/<area>/`; in `@lorebay/ui`, `{primitives,patterns,blocks,brand,marketing}/`, `blocks/account/` included, and `product/<area>/` |
| `account`, `accountAccess`, `agents`, `agentPages`, `connectAi` | `next/auth/`, `account*`, `auth*`, `forgot-password*`, `new-password*`, `second-step*`, `use-second-step*`, `settings*`, `personal*`, `sign-*`, `setup-link*`, `unsubscribe*`, `link-notice*`, `notice-change*`; `accountAccess`: `views/agents/joining/{consent-view,org-pick}`, `views/account/accounts/sign-in/cli-sign-in-view.*`, and by name `cli-code*`, `consent*`; `agents`: `agent*`, `my-agents*`, `connector*`, `use-agent*`, `use-join*`, `@lorebay/ui` `product/widgets/connected-tools/`; `agentPages`: `views/agents/{agent-view,disconnect}/`, `views/agents/joining/connector-view.*`, `views/agents/my-agents/failed-recovery.*`, `tables/connector.*`, and `agent*`, `my-agents*`, `connector*`, `use-agent*`, `use-join*`; `connectAi`: `views/agents/{connect-ai/,join-prompt/,joining/connector-view.*}` and by name `join-tools*`, `connect-ai*`, `use-join-control*` |
| `apiReference`, `audit`, `catchUp` | `shell/api-reference/` and `api-reference*`; `views/people/audit-log/` and `audit*`; `views/catch-up/` and `inbox*`, `feed*` |
| `dataExport` | `views/export/`, and by name `exports*`, `use-export*`, `export-{client,page,read}*`, `settings-export*`, `namespace-export*` |
| `files`, `tasks`, `taskBoard`, `taskFiles`, `taskOffer`, `people`, `requests`, `requestPages`, `focusedRequest`, `requestProjection` | by name `file*`, `notice-files*`; `task*`, `use-task*`; `taskBoard`: `views/spaces/tasks/tasks-board/`; `taskFiles`: `views/spaces/tasks/task-page/add-file.*`; `taskOffer`: `views/spaces/tasks/task-page/offer-*` and by name `task-offer*`; `core-roles.ts` and `member*`, `people*`; `request*`, `focused-request*`, `review-decision*`, `answer-action*`; `requestPages`: `views/spaces/requests/{waiting-on-people,hand-off}/` and by name `request*`, `focused-request*`, `review-decision*`, `answer-action*`; `focusedRequest`: `views/spaces/requests/focused-request/` and `next/pages/{focused-request-client,request}.*`; `requestProjection`: `next/pages/request-projection.ts` |
| `goalOutlines`, `goalPages` | `views/spaces/outlines/goal-live-view/`; `views/spaces/goals/{goal-page,goals-list}/` (not `goal-page/checks-tab.tsx`) |
| `agentWidgets`, `fileWidgets`, `goalCards`, `goalChecks`, `goalLive` | `@lorebay/ui`: `product/widgets/{agent-spend,asked-by-you}/`, `product/agents/spend-figure/` (not `cumulative-label.ts`); `fileWidgets`: `product/widgets/{cant-open,evidence-for-checks,storage}/`; `goalCards`: `product/goals/{proposal-card,finding-form,span-strip,update-card,goal-history}/`; `goalChecks`: `product/goals/{check-row,target-readings}/`; `goalLive`: `product/goals/live-view/` |
| `widgetPatterns`, `charts`, `goalCharts`, `diffView`, `markdownEditor` | `@lorebay/ui`: `patterns/widget-{grid,gallery}/`; `charts`: `patterns/{timeline-chart,line-chart,age-histogram,bar-series}/`; `goalCharts`: `patterns/{period-grid,map-graph}/`; `diffView`: `patterns/diff-view/`; `markdownEditor`: `patterns/markdown-editor/` |
| `home`, `homeWidgets`, `homeOnlyWidgets`, `knowledge`, `knowledgeReview`, `knowledgeServer`, `library`, `pageServer` | `start*`; `homeWidgets`: `product/widgets/goals/home-content.tsx`; `homeOnlyWidgets`: `product/widgets/{since-you-looked,live-now}/home-content.tsx`, `product/widgets/{this-week,done-lately,get-started}/`; `knowledge*`, `next/{actions,handlers}/personal-context*`; `knowledgeReview`: `views/spaces/knowledge/review/` (with `knowledge` for `reviewActions`); `knowledgeServer`: `server/knowledge{,-review}.ts`; `views/spaces/knowledge/{library,editor,health,personal-context}/`, `next/pages/knowledge*`; `pageServer`: exclusive server-only strings in `next/pages/{home,overview,overview-data,space-front,task}.*` and `next/actions/space-layout.ts` (sent to no page) |
| `spaces`, `spaceManage`, `spaceOverview` | `widgets.ts`, `next/layouts/space*`, `next/pages/{file,task}-panel-error.tsx`, `views/spaces/{files/files-page/files-loading,tasks/task-page/task-loading,spaces/members/members-model,spaces/space-settings/space-settings-loading}.*`, rest of `views/spaces/`, `space*`, `unpin*`, `join-space*`, `namespace*`, `notice-namespace*`; `spaceManage`: `views/spaces/spaces/{space-settings,members,remove-someone}/`, `space-{settings,members}*` (not `-loading`); `spaceOverview`: `views/spaces/spaces/space-overview/` (not `model.ts`), `overview*`, `use-setup-card*`, `@lorebay/ui` `product/widgets/{waiting-on-people,deadlines,since-you-looked,knowledge-health,live-now}/` (`home-content.tsx` is `homeOnlyWidgets`) |
| `shared`, `shell` | `@lorebay/ui` `product/agents/{harness-logo/,spend-figure/cumulative-label.ts}` and the short check-state labels from `product/goals/check-pips/`; `shell`: `next/pages/agent-panel-error.tsx`, `views/catch-up/catch-up/feed/feed-loading.tsx`, everything else |
| `stepUp`, `goalStepUp`, `requestStepUp`, `requests` | shared, goal and Rule decision words in `views/spaces/requests/step-up/{rule-step-up,goal-step-up,step-up-shell}*` and by name `request-step-up*` |
| `requestReview`, `stepUpView` | `views/spaces/requests/waiting-on-you/review-evidence.*` and shared receipt/provenance/proof-check words in `views/spaces/requests/step-up/{step-up-view,evidence}.*`; `stepUpView`: screen words in `views/spaces/requests/step-up/{step-up-view,evidence}.*` (add `web.stepUpView` where a host draws `StepUpView` directly, through a goal live view, or by passing `approvalStepUp` to `TaskPageView`) |
