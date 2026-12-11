# lorebay-web-api

`lorebay-web-api` serves Core's Web API through `WebApiState`. Hosts supply
Core's `LibraryState`, a `CallerResolver` accepting person and agent sign-ins,
and shared `FileStreams` and `UploadSlots`. `routes()` exports paths relative
to the host's API prefix. `file_routes()` serves authenticated namespace
upload and content routes under `/v1` with streaming limits and download
security headers.
`openapi()` documents every route served by both routers. Namespace reads
include the canonical web address, org role (null for Personal), and the
caller's policy permissions, including Host permission names.
Neither router installs a global fallback. A space's path segment is its slug
or its ID, and an item's is its key, such as `T-41`, or its ID. Full task
answers include their space's ID, current slug and name.

`knowledge/propose` accepts `{proposals: [...], task_id?: ...}` and returns
`{requests: [...]}`. Each parent names `waits_on`, assignment history and
its proposals. A single child supplies the top-level target; a batch has a
null target and retains every child's target and outcome. Revision bodies
require `proposal_id`. Knowledge proposal decision paths take child UUIDs,
or an entry K-key when it has exactly one open proposal. Proposed entries
have identity and state but no effective version or applied content.
`state` describes the entry's current lifecycle even when a historical
version is read; the requested version retains its own kind and content.

## Usage

Run from the repository root:

```bash
moon run libs/rust/web-api:format libs/rust/web-api:lint libs/rust/web-api:build
```
