# @lorebay/e2e

The TypeScript journey suite. It runs against any Lorebay server through a
`Target`, which holds what discovery can't say: the surface bases, the CLI
under test, the trusted authority, the mailbox, the capabilities the server
must publish, its timers, and a way to make an org.

## Usage

Run from the repository root:

```bash
moon run tests/e2e-ts:format tests/e2e-ts:lint tests/e2e-ts:typecheck
```

## Docs

Start at the [docs overview](../../docs/overview.md).
