# lorebay-config

`lorebay-config` provides sectioned server configuration. `load_sections`
applies a JSON file, a dotenv file, and environment variables in that order
over the target type's serde defaults. Variables use
`<PREFIX>__<SECTION>__<FIELD>`, and the loader rejects unknown keys in known
sections while ignoring unrecognized top-level keys.

## Usage

Run from the repository root:

```bash
moon run libs/rust/config:format libs/rust/config:lint libs/rust/config:build libs/rust/config:integration
```
