# @lorebay/e2e

The end-to-end suite, on Playwright Test. Journeys reach a Lorebay server
only through a `Target`, which holds what discovery can't say: the surface
bases, the CLI under test, the trusted authority, the mailbox, the
capabilities the server must publish, its timers, and a way to make an org.
A host's own suite builds its config with `coreConfig` and writes its
journeys with this package's `test`.

## Usage

Run from the repository root:

```bash
moon run tests/e2e:format tests/e2e:lint tests/e2e:typecheck
```

## Invariants

- A target that names an authority file has its server send that
  authority's certificate in its chain: the browser trusts the authority
  only by its key.

## Docs

[E2E tests](../../playbook/topics/testing.md#e2e-tests)
