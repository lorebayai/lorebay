# Rust HTTP Services

How a Rust edge service serves REST. Imported by the `AGENTS.md` of every
Rust edge service, beside [rust-services.md](rust-services.md).

## Libraries

- Routing, middleware, health probes, body extraction and problem responses
  follow [lorebay-http](../../libs/rust/http/README.md). Token verification
  and route policies follow [lorebay-auth](../../libs/rust/auth/README.md),
  and error codes follow
  [lorebay-problem](../../libs/rust/problem/README.md). This fragment covers
  only what those libs leave to the service.

## Layout

- `src/api/mod.rs` builds the service's root `PolicyRouter`, nesting each
  API version under its prefix, such as `/v1`. A public service, one that
  callers on the internet reach through the load balancer, builds one per
  listener, and a Host's server takes the shared routers from
  `lorebay-server`'s builder beside them.
- A Host's server must mount its own routes from one module per area,
  `src/api/<area>.rs`, which names the surface each route group gates on. A
  group whose gate is off must stay mounted and answer 501 before it checks
  the method, content type or body.
- A public service's endpoints under `/api/v1` follow
  the Core Web API's envelope where it differs from this fragment, such as in
  paths, errors and results.
- `src/api/v1/<resource>.rs` holds one resource's handlers and its request
  and response types, such as `src/api/v1/stories.rs`.
- Paths name resources with lowercase plural nouns, joining words with
  hyphens: `/v1/stories/{story_id}`, `/v1/reading-lists`.
- A resource each user has exactly one of is a singleton: its path names it
  with no ID, and only `GET` and `PATCH` serve it, such as `/v1/inbox` and
  `/v1/me/notifications`.

## Requests and responses

- Request and response types are data structs per
  [rust.md](../languages/rust.md#errors-and-data-structures) and derive
  `ToSchema`. Requests also derive `Deserialize` and `Validate`, responses
  `Serialize`.
- JSON members are snake_case, the Rust field names serde writes by default
  and the form lorebay-problem's field paths use.
- IDs travel as UUID strings, and times as RFC 3339 strings in UTC.
- List endpoints take lorebay-http's `PageQuery` and return its `Page`, with
  cursors from lorebay-database.
- Field rules that need no stored data, such as lengths, ranges and formats,
  are `validator` attributes on the request type, so `ValidatedJson` rejects
  them with 422 `validation.failed`. Rules that need stored data, such as a
  taken slug, belong to the domain function.
- Request and response types never reach the domain layer. A handler
  converts the request into the domain function's input, and the domain
  result into the response type, with `From` or `TryFrom`.
- Request and response types never derive SeaORM traits or expose entity
  types in their fields.

## Handlers

- A handler extracts its inputs, calls one domain function and converts the
  result. It holds no business rule.
- A handler returns `Result<T, ProblemResponse>`, and `?` converts the
  domain error.
- A handler passes the verified caller's user ID to the domain function,
  from `principal.user_id` or from an extractor that wraps the `Principal`,
  never the `Principal` itself.
- Methods and statuses:

  | Operation | Method | Success |
  | --- | --- | --- |
  | Read one resource or a list | `GET` | 200 with the resource or list |
  | Create | `POST` on the collection | 201 with the created resource |
  | Record an event the caller never reads back | `POST` on the event collection | 204 with no body |
  | Change some fields | `PATCH` on the resource | 200 with the updated resource |
  | Delete | `DELETE` on the resource | 204 with no body |

## Policies and exposure

- Each route takes the narrowest policy its callers need: `Authenticated`,
  unless the endpoint serves signed-out users.
- Browser code never calls an edge service, so `http.cors_allowed_origins`
  stays empty. BFFs call edge services from the server,
  and a public service, such as a Host's server, is also called by agents'
  tools, the CLI and scripts.
- A public service serves its BFF-only routes on its Internal listener,
  which the load balancer never routes to, apart from its Public listener. A
  BFF-only route is never public.

## OpenAPI

- Every handler carries `#[utoipa::path]` listing its request body, its
  success response and each problem code it returns, as a `Problem` response
  with the code's status.
- The service's OpenAPI document is its root router's
  `PolicyRouter::openapi()`, with `info` set to the crate's name and
  version.
- The service serves the document at `GET /openapi.json` under
  `AuthPolicy::Public`. A public service serves its internal router's
  document, on its Internal listener alone, so it describes the BFF-only
  routes and the `/api/v1` routes the BFF calls.
