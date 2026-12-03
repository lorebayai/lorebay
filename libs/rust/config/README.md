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

## Invariants

Settings use plain structs, unit-variant enums, maps, lists, and scalars. A
choice with data uses a struct with a unit-enum `kind` field beside its data
fields. The settings owner checks each kind's rules after loading.

Enums with data, `#[serde(untagged)]`, and `#[serde(flatten)]` are unsupported.
Serde can buffer content for these shapes and discard unknown keys before the
loader can report them. `config` 0.15 panics when a string names an externally
tagged variant with data.
