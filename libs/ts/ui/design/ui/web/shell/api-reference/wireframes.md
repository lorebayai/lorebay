# API reference

The API reference screen's text wireframes, one state per heading.
[Navigation screens](../overview.md) explains the marks they use.

## API reference

A standalone public page outside the app shell, reached directly at `/docs/api`
or from Settings under Developer › "API reference ›" where `api_reference` is
released. It works for signed-in and signed-out readers alike and reads
`<api base>/v1/openapi.json` without credentials. It lists only the routes the
public OpenAPI document includes.

The header holds the Lorebay mark, the page title ("API reference"), the
document's version, the public API base address in monospace with copy, and a
single link back to the start page. Below the header, an index column stays in
view on wide screens with a search field (matching route path, method, summary,
operation ID or problem code) and route groups ordered by their first resource
segment. When a group holds two or more distinct paths that share a leading
start, the index shows that shared start once above the group's entries and
lists each entry's remaining path, wrapping at a slash when it is still too
long. Each link keeps the full method and path in its accessible name and on the
route card itself, so no two different paths look the same without hovering.

The main column opens with the document's description when present, followed by
grouped route sections. Each route is a sheet with a colored method chip (`GET`,
`POST`, `PATCH`, `PUT`, `DELETE`), the monospace path, its summary and a
disclosure that opens:

- Authentication note ("No sign-in required", "Optional bearer token" or "Bearer token").
- Description and operation ID.
- Arguments table (name, location, required, type and description).
- Request body (content type, description and schema fields or alternatives).
- Answers (status, description, content type and schema fields or alternatives).
- Problem codes (HTTP status, monospace code and description for `4xx`/`5xx`
  answers).
- Referenced schemas are listed in a Types section at the bottom and linked
  from field and payload type names.

```text
┌──────────────────────────────────────────────────────────────────────────┐
│ Lorebay                                                       Back       │
│ API reference                                          v1.0.0            │
│ Base URL: https://api.lorebay.example.com                       [Copy]   │
├─────────────────────────┬────────────────────────────────────────────────┤
│ [Search routes…      ]  │ An unsupported method returns 405…             │
│                         │                                                │
│ DISCOVERY               │ DISCOVERY                                      │
│ /v1                     │ ┌────────────────────────────────────────────┐ │
│   GET /discovery        │ │ GET  /v1/discovery            No sign-in › │ │
│   GET /openapi.json     │ │ Public server capabilities and bases       │ │
│                         │ └────────────────────────────────────────────┘ │
│ AGENTS                  │                                                │
│ /v1/namespaces          │ AGENTS                                         │
│ /{namespace}            │ ┌────────────────────────────────────────────┐ │
│   GET  /agents          │ │ GET  /v1/namespaces/{namespace}/agents   ⌄ │ │
│   GET  /agents/{agent}  │ │ List agents in a namespace                 │ │
│   POST /agents/{agent}  │ │                                            │ │
│        /disconnect      │ │ ARGUMENTS                                  │ │
│   DELETE /spaces/{space}│ │ limit   query   integer   Page size        │ │
│          /agents/{agent}│ │ cursor  query   string    Pagination token │ │
│                         │ │                                            │ │
│                         │ │ ANSWERS                                    │ │
│                         │ │ 200  application/json  { items, next_cur…} │ │
│                         │ │                                            │ │
│                         │ │ PROBLEM CODES                              │ │
│                         │ │ 401  auth.unauthorized                     │ │
│                         │ │ 401  session.ended                         │ │
│                         │ │ 500  server.internal                       │ │
│                         │ └────────────────────────────────────────────┘ │
└─────────────────────────┴────────────────────────────────────────────────┘
```

Stories in Storybook:

- API reference
- API reference on a phone
- Long paths
- Long paths on a phone

## API reference on a phone

One column. The header stacks the title, version and base address above the
search field. The desktop sidebar index is hidden; route groups stack directly
below the search field with touch-sized disclosure headers (at least 44px
tall). Parameter and answer rows stack cleanly without horizontal page
overflow; wide code or paths scroll inside their own containers.

```text
┌───────────────────────────────┐
│ Lorebay                  Back │
│ API reference          v1.0.0 │
│https://api.lorebay.example.com│
│ [Copy]                        │
├───────────────────────────────┤
│ [Search routes…             ] │
├───────────────────────────────┤
│ DISCOVERY                     │
│ ┌───────────────────────────┐ │
│ │ GET  /v1/discovery      › │ │
│ │ Public capabilities       │ │
│ └───────────────────────────┘ │
│ NAMESPACES                    │
│ ┌───────────────────────────┐ │
│ │ GET  /v1/namespaces     ⌄ │ │
│ │ List namespaces           │ │
│ │                           │ │
│ │ ARGUMENTS                 │ │
│ │ limit · query · integer   │ │
│ │ Page size                 │ │
│ │                           │ │
│ │ PROBLEM CODES             │ │
│ │ 401  auth.unauthorized    │ │
│ └───────────────────────────┘ │
└───────────────────────────────┘
```

## Search with no matches

When the search query matches no route, the index shows none and the main
column centers an empty state ("No routes match this search") with a Clear
search action that returns focus to the search field.

Stories in Storybook:

- Search with no matches
- Search with no matches on a phone

## Loading

The standalone header stays in view with skeleton blocks for the version,
description and route sheets (`aria-busy="true"`).

Stories in Storybook:

- Loading

## Error

When the OpenAPI document cannot load or is invalid, the standalone error state
renders the snapped-rope seal, a title, one short line and a primary Try again
button.

Stories in Storybook:

- Error

## Empty document

When the document parses cleanly with zero paths, an empty state says "No
public routes are listed."

Stories in Storybook:

- Empty document
