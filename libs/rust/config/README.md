# lorebay-config

`lorebay-config` provides sectioned server configuration. `load_sections`
applies a JSON file, a dotenv file, and environment variables in that order
over the target type's serde defaults. Variables use
`<PREFIX>__<SECTION>__<FIELD>`, and the loader rejects unknown keys in known
sections while ignoring unrecognized top-level keys. `comma_list` reads
lists from a JSON array or a comma-separated string. `load_config` applies
the same three `ConfigSources` layers over `T::default()` and reports
`ConfigError`; its unknown-field handling follows the target type's serde
rules.

## Usage

Run from the repository root:

```bash
moon run libs/rust/config:format libs/rust/config:lint libs/rust/config:build libs/rust/config:integration
```

`load_config::<T>(&ConfigSources)` requires `T: Default + Serialize +
Deserialize`. Consumers validate their sections after loading. The loader
never changes process state. Diagnostics name paths and keys without
showing values or line contents.

## Configuration

Environment paths use `<PREFIX>__SECTION__FIELD`. Dotenv substitutions in
`load_config` use earlier file assignments, then the supplied environment
map; they never read the ambient process environment.

## Invariants

For `load_sections`, settings use plain structs, unit-variant enums, maps,
lists, and scalars. A choice with data uses a struct with a unit-enum `kind`
field beside its data fields. The settings owner checks each kind's rules
after loading.

Enums with data, `#[serde(untagged)]`, and `#[serde(flatten)]` are unsupported.
Serde can buffer content for these shapes and discard unknown keys before the
loader can report them. `config` 0.15 panics when a string names an externally
tagged variant with data.
