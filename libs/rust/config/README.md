# lorebay-config

`lorebay-config` provides sectioned server configuration. `load_sections`
applies a JSON file, a dotenv file, and environment variables in that order
over the target type's serde defaults and returns `Loaded<T>` with the settings
and every unknown key path (top-level or nested). Variables use
`<PREFIX>__<SECTION>__<FIELD>`. Callers pass `Loaded.unknown` to `Checks::new`,
check each section through `Group`, and call `Checks::finish` to return
`SectionsError::Problems`. `comma_list` reads lists from a JSON array or a
comma-separated string. `Group::duration` and `Group::size` check text such as
`15m` or `8MiB`, held as `DurationText` and `SizeText`; `Checks::finish` returns
the numbers the configuration sets. `Group::at_most` refuses a number above the
one it must not exceed, naming both. Errors use `SectionsError`.
Call `process_environment(prefix)` to populate `SectionSources::environment`.

## Usage

Run from the repository root:

```bash
moon run libs/rust/config:format libs/rust/config:lint libs/rust/config:build libs/rust/config:integration
```

Consumers validate their sections after loading. The loader
never changes process state. Diagnostics name paths and keys without
showing values or line contents.

## Configuration

Environment paths use `<PREFIX>__SECTION__FIELD`. Dotenv substitutions in
`load_sections` use earlier file assignments, then the supplied environment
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
