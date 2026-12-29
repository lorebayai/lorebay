# lorebay-types

Shared primitives for library consumers include the redacted `Secret<T>`,
`sha256_hex`, `HashKey` and `LimiterKey` for keyed hashes, the cursor codec,
conversion from `SystemTime` to Unix
milliseconds, `now_millis`, the injectable `Clock` and `SystemClock`,
`Parts`, a map holding one value per type, `Bases`, the surface addresses a Host
puts in `Parts`, `Surface`, the name of a part of the product that release gates
turn on or off, and the `Unsupported` error a port's adapter returns for an
operation it doesn't offer.
`Reference` tells whether a caller typed an ID or a name, `is_id_shaped` marks the text no name
may have, and `same_record` resolves an ID and a name sent together.
Hidden-text classification is shared by text writes and file extracts.
`target_sentence` writes the words of a target check that has none, which
clients compare a check's words with.
`tool_beside` and `tool_base_name` keep a tool from being named twice beside
its agent.
The text ceilings are the upper bounds of the database's length checks.
`RESERVED_WORDS` and `is_reserved` define reserved first path segments.
The cursor codec also encodes keyset positions bound to a list, a caller
and a version. The crate has no database, MCP or async dependency.

## Usage

Run from the repository root:

```bash
moon run libs/rust/types:format libs/rust/types:lint libs/rust/types:build libs/rust/types:test libs/rust/types:integration
cargo doc -p lorebay-types --no-deps --open
```

## Invariants

Keep secrets in `Secret<T>` and reveal them only where their value is needed.
Serialization preserves the value; never serialize a secret into a log.
