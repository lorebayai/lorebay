# lorebay-web-api

`lorebay-web-api` serves Core's Web API through `WebApiState`. Hosts supply
Core's `LibraryState`, a `CallerResolver` accepting person and agent sign-ins,
and the signed-URL `LocalFiles` store. `routes()` exports paths relative to
the host's API prefix; `files::routes()` serves `/files/{location}` at the
root, with streaming body limits and download security headers. Neither
router installs a global fallback.

## Usage

Run from the repository root:

```bash
moon run libs/rust/web-api:format libs/rust/web-api:lint libs/rust/web-api:build
```
