# Rust HTTP Services

How a Rust service serves the Web API over HTTP with axum. Imported by the
`AGENTS.md` of every Rust service that serves it, beside
[rust-services.md](rust-services.md).

## Layout

- `src/api/mod.rs` builds the Web API router, which `run` nests under its
  version prefix, such as `/api/v1`. Its fallbacks answer an unknown path
  or method with a problem, not an empty body.
- `src/api/v1/mod.rs` declares every route. `src/api/v1/<resource>.rs`
  holds one resource's handlers and its request and response types, such as
  `src/api/v1/space_members.rs`.
- Paths are lowercase, with words joined by hyphens. A collection is a
  plural noun, and one of its items follows it by key:
  `/spaces/{space}/members/{username}`.

## Requests and responses

- Request and response types are data structs per
  [rust.md](../languages/rust.md#errors-and-data-structures). Requests
  derive `Deserialize`, with `#[serde(deny_unknown_fields)]` on JSON bodies,
  except a body with a `#[serde(flatten)]` field, which serde can't combine
  with it. Responses derive `Serialize`.
- JSON members are snake_case, the Rust field names serde writes by
  default.
- Every success body is an `Envelope`: the result under `data`, and
  `meta`. A list takes `page_size` and `cursor` in its query and returns the
  next page's cursor as `meta.next_cursor`.
- Request types check the protocol's field shape and convert inputs to
  domain types with `TryFrom`. The domain types check shared field rules.
  Rules that need stored data belong to the domain function.
- Request and response types never reach the domain layer. A handler
  converts the request into the domain function's input, and the domain
  result into the response type, with `From` or `TryFrom`.
- Request and response types never derive SeaORM traits or expose entity
  types in their fields.

## Handlers

- A handler extracts its inputs, calls one domain function or one library
  operation, and converts the result. It holds no business rule.
- A handler takes each extractor as a `Result`, such as
  `Result<Json<T>, JsonRejection>`, and turns a rejection into the matching
  `ApiError`, so a malformed path, query or body answers with a problem.
- A handler returns `Result<T, ApiError>`, and `?` converts the domain
  error.
- A handler takes the verified caller from its extractor and passes it to
  the domain function. No handler reads a token itself.
- Methods and statuses:

  | Operation | Method | Success |
  | --- | --- | --- |
  | Read one resource or a list | `GET` | 200 with the resource or list |
  | Create | `POST` on the collection or the new item | 201 with the created resource |
  | Change some fields | `PATCH` on the resource | 200 with the updated resource |
  | Delete | `DELETE` on the resource | 200 with `data` set to `null` |

## Problems

- Every error answers with an RFC 9457 problem, as
  `application/problem+json`: `type`, `title`, `status`, `code` and
  `errors`, the list of `{ field, code, message }` for each invalid input.
- `code` is lower snake case, the area and the problem joined by a dot,
  such as `space_member.not_found`.
- `ApiError` maps each variant to its status and code in one `match`.
  Domain errors convert into it with `From`, and an internal failure is
  logged there and answers `server.internal` with no cause.
