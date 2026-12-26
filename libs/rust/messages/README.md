# lorebay-messages

`lorebay-messages` words the sentences a person reads, such as refusals,
field errors, previews and notices, in their language. A `Message` is the ID
of a [Fluent](https://projectfluent.org) message with its values, and
`Catalogs` picks a request's language and checks translations. Every crate
that answers a person in words uses it, and so does a Host.

## Usage

A crate keeps its sentences in `messages/<locale>/<area>.ftl` and lists the
files, sorted, in `src/messages.rs`:

```rust
pub const FILES: &[File] = &[File::new(
    "en",
    "problems",
    include_str!("../messages/en/problems.ftl"),
)];

pub static MESSAGES: Catalog = Catalog::new(FILES);
```

`message!` builds a message and fails the compile unless the English message
takes exactly the values given:

```rust
let detail = message!(messages, "task-title-too-long", limit = Value::Count(200));
```

A value is text, quoted words, a count for a plural, a duration, a number,
a size, a list, a time or another message. English keeps its shapes byte for
byte; other languages take theirs from ICU4X, joined by the messages in
`messages/<locale>/formats.ftl`, which `Catalogs` always holds.
`render_notice` words a notice: at any depth, values from outside the
catalogs lose their bidirectional embeddings, overrides and isolates, and
all but quoted words stay on one line. `render_html` words a message for
mail, with each value from outside the catalogs in `<bdi>`, except one the
message also `select`s on: select on a kind, show a name, and pass them as
two values.

To convert a crate that still passes strings:

1. Move each sentence to a file in `messages/en/`, one ID a sentence, and add
   each new file's `File::new` line.
2. Build the message with `message!`. Helpers that fill a problem already take
   `impl Into<Message>`.
3. Remove the crate's `features = ["untranslated"]` last. A sentence still
   written as a string then fails to compile.

To store a refusal and read it back later, write `Message::values` beside its
code (only text and counts are accepted; take a Host's from
`Catalogs::storable_values`) and rebuild it with `Catalogs::stored`, which
falls back to `stored-unknown` if the code or any value it needs is missing.
`message_id` turns a code's `.` and `_` into `-`.

Run from the repository root:

```bash
moon run libs/rust/messages:format libs/rust/messages:lint \
  libs/rust/messages:test libs/rust/messages:integration
```

## Invariants

- A problem code's message ID is the code with `.` and `_` as `-`, and its
  title is that message's `.title`.
- A Host's message IDs carry its prefix, as its codes do.
- Only a crate that isn't converted turns on `untranslated`, and never from
  `[dev-dependencies]`. Test dependencies and the isolated
  [journey daemon build](../../../tests/e2e/README.md#usage) may turn on
  `fixture-locale`, which offers the fixture language `qaa`.
