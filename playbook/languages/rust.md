# Rust

## Crates and dependencies

- Crate placement, naming and project boundaries must follow the layout
  and dependency rules the repo's contributor docs give.
- Tools must be binary-only crates with `src/main.rs` and no `src/lib.rs`.
- Every third-party dependency version or git pin must be declared once in
  the root `Cargo.toml` `[workspace.dependencies]`. Crates must inherit it
  with `name = { workspace = true }`, adding `features` when needed; a crate
  must not declare a dependency version.
- A `[workspace.dependencies]` entry must carry only the features every
  crate that inherits it needs, with `default-features = false` when one of
  them does not need the defaults.
- Before adding or porting a dependency, its author must run
  `cargo info <crate>` and use its latest stable release. Ported code must
  adapt to that release rather than copy a version from another repository.
  An older pin may be used only when adaptation is impossible, with a
  one-line comment in the root `Cargo.toml` naming the cause.
- The crates of a vendored repository are the exception: they are path
  dependencies into its submodule, which the workspace excludes, and they
  move together with the submodule's pin.
- A dependency's license must be on the allow list in `deny.toml`, and the
  repo's `deny` tasks must pass with it.
- After changing workspace members or dependencies, its author must refresh
  `Cargo.lock` with `cargo update --workspace` before running locked checks.
  It adds missing entries without upgrading the ones already locked.
  `Cargo.lock` must be committed.
- Crates must inherit package fields from `[workspace.package]` and lints
  with `[lints] workspace = true`; they must not define their own lint tables.
- A crate must not declare Cargo `[features]` unless a consumer must be able
  to omit a heavy optional dependency.
- Rust projects must declare `language: rust` and their layer in `moon.yml`,
  and list in `dependsOn`, by crate name, every workspace crate they build
  on, directly or through another, dev-dependencies included. moon infers no
  crate dependency from `Cargo.toml`.

## Checks and lint policy

- Rust checks must use stock stable rustfmt and Clippy. A new convention
  must have a stock check unless this fragment states why it stays unchecked.
- Authors must run `cargo fmt` and the tests the change adds or edits, by
  name, or `cargo check` where none compiles the changed crate, following
  [contribution.md](../core/contribution.md#ci). CI runs Clippy;
  `moon run <project>:lint` reproduces its failure.
- Tools must inherit only `format`, `lint` and `build`, with no `test` task.
- The shared `format`, `lint` and `build` tasks in `.moon/tasks/rust.yml`,
  `test` in `rust-test.yml` and `integration` in `rust-integration.yml` take
  the `src/**/*` and `Cargo.toml` of every `dependsOn` crate through the
  input `{ project: "^", filter: ["src/**/*", "Cargo.toml"] }`. In a crate
  with dependencies, a task its `moon.yml` defines with `@group(rust)` adds
  the same input. Another crate's other files come in as a named project
  input, such as
  `{ project: "lorebay-core", filter: ["tests/api/helpers/sqlite_busy.rs"] }`.
  moon picks the tasks a change affects by their inputs, so a crate missing
  from `dependsOn` lets a change to it skip the crate's checks.
- Every `moon.yml` must name other projects by crate or package name, never
  by path, in `dependsOn`, task deps and project inputs. A `moon.yml` under
  `libs/` must also name no file by a workspace-root path (`/...`) and run no
  task from the workspace root, so a host's moon workspace can list the
  crate from a vendored copy. Root files every crate shares stay in
  `.moon/tasks/`.
- These moon rules stay unchecked: moon doesn't compare `dependsOn` with
  `Cargo.toml`, and a project path that names a host's own project in its
  workspace still resolves.
- Formatting fixes should use `cargo fmt`; automatic lint fixes should use
  `cargo clippy --fix`. Authors must review automatic fixes and rerun the
  corresponding checks.
- Code must pass the workspace lint policy in the
  [root manifest](../../Cargo.toml) and [Clippy settings](../../clippy.toml),
  including the lint task's `-D warnings`. Every rustc and Cargo warning is
  an error too, including one that was there before the change.
- Code must not use unsafe code; the workspace forbids it.
- Production code must not use `unwrap`, `expect`, `panic!`, `todo!`,
  `unimplemented!` or `unreachable!`, or leave `dbg!`, stdout or stderr
  debugging output. Tests may use the panic, unwrap, expect, debug and print
  exemptions configured in `clippy.toml`.
- A justified lint exception must use
  `#[expect(clippy::<lint>, reason = "...")]` on the narrowest item, never
  `#[allow]`. A tool that prints its output to stdout must put
  `#![expect(clippy::print_stdout, reason = "...")]` at its crate root.
- Tests must follow [testing.md](../topics/testing.md). Comments and public
  documentation must follow [code-comments.md](../core/code-comments.md);
  READMEs and agent instructions must follow
  [documentation.md](../core/documentation.md).

## Modules and file order

- Public APIs must be flat: modules should stay private with `mod x;` and
  expose their public items through `pub use x::*;`. Consumers must import
  the re-exported paths.
- Types must be imported at the top of the file rather than written as
  inline full paths; code must pass `clippy::absolute_paths` with its
  two-segment limit.
- Files must place `use` declarations first, then public items, then private
  items. Public items must follow this order: modules and re-exports,
  constants, types, traits, enums and structs, their implementations,
  functions. Test placement must follow
  [testing.md](../topics/testing.md#unit-tests).

## Errors and data structures

- Every error type must use `thiserror`. Wrapped dependency errors must use
  `#[error(transparent)]` and `#[from]`; error variants must omit the `Error`
  suffix.
- Public traits must not have an associated `type Error`. Trait boundaries
  whose backends fail in unrelated ways must use `anyhow::Result`; callers
  that branch on variants must receive a concrete shared error type.
- Startup and configuration errors must give operators enough context to
  identify the invalid input and correct it.
- Data structs, including configuration, DTOs, requests, responses and
  options, must derive `TypedBuilder`, `Clone` and `Debug`, with
  `#[builder(field_defaults(setter(into)))]`. Structs holding no data may
  omit `TypedBuilder`. Validated inputs must use checked constructors when a
  generated builder would bypass their validation. Generated SeaORM entities
  are exempt and follow the [entity rules](../topics/seaorm.md#entities).
- Every enum must order variants alphabetically, A to Z, as checked by
  `clippy::arbitrary_source_item_ordering`. An enum whose declaration order
  carries meaning, such as one deriving `PartialOrd` or `Ord`, must preserve
  that order with
  `#[expect(clippy::arbitrary_source_item_ordering, reason = "...")]`.

## Readability and idioms

- Function bodies must stay within Clippy's 60-line limit
  (`clippy::too_many_lines`). Functions must have at most five parameters
  (`clippy::too_many_arguments`); more inputs must become a struct.
- Code must pass `clippy::excessive_nesting` at threshold 5. Clippy counts
  enclosing items: an ordinary `impl` method may have three nested
  control-flow levels, and a fourth fails; a free function may have four.
  This check must not be treated as uniform enforcement of three
  control-flow levels. Authors should flatten nesting with early returns
  and extracted functions.
- Behavior choices must use enums rather than behavior-flipping booleans.
  Functions must have at most one boolean parameter
  (`clippy::fn_params_excessive_bools`), and structs must have at most three
  boolean fields (`clippy::struct_excessive_bools`).
- Identifiers and shared literals must be named constants. This rule stays
  unchecked because stock tools cannot distinguish those values from
  incidental literals.
- Code should prefer iterators over indexed loops, `?` over
  error-propagating `match`, `Option` combinators over manual unwrapping,
  and `From` or `Into` over custom `to_*` conversions.

## Numbers are settings

- A limit, timeout, interval, retention, lifetime, size, count or rate a
  change adds must be a setting. Each has a default, so a server starts
  without it.
- What the server reads is grouped in the shared server library by what an
  operator thinks about; a client or a service of its own keeps its own. A
  crate must take only the values it reads, never the whole configuration,
  another crate's section or the environment, and must check them itself where
  it builds them, relations included. The top must hold no other crate's
  rules.
- Such a number may be a named constant only when changing it breaks a
  protocol, a stored format, a cryptographic size, a third party's limit or
  correctness between servers. A one-line comment must say which. A text
  length is no exception: it is a setting below the ceiling the database
  checks.
- What differs by organization must go through Entitlements. Text people read
  must take the number from the setting.

## IDs and names

- Slugs, usernames and keys are for addresses and text people read. Anything
  stored, checked, compared, bound into a token, given to a job or saved by a
  client must use the ID. What a client saves must also be kept apart by
  organization.
- Every API route, MCP tool and command a change adds that takes a name must
  take the ID too and return it. An ID that finds nothing must not be tried as
  a name, and an ID and a name of different records must be refused.
- An org slug or username a namespace gave up must not go to another
  namespace, except when an unconfirmed sign-up is discarded.
- The author and the reviewer must answer: what happens after a rename, after
  a stranger asks for the old name, after the person leaves, and for someone
  in two organizations?

Both sections stay unchecked: stock tools can't tell a setting or a name from
another value.
