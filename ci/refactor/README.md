# Refactor checks

The temporary checks that track the restructure of this repo. The `refactor`
job of `.github/workflows/refactor.yml` runs `run.sh`, which runs every row
below and prints PASS or FAIL for each. Nothing else in the repo reads this
folder.

## Usage

Run every row from the repo root:

```bash
bash ci/refactor/run.sh
```

- **Rows.** `checks.toml` holds one row per known violation,
  `{ id, fixed_by, state, run }`. `run` is one shell line, run from the repo
  root; a check that needs more lives in `checks/<id>.sh`. A row fails when
  `run` exits non-zero, or when any `cargo test` in it runs no test; empty
  test binaries within one `cargo test` are fine.
  `absent <git grep args> [-- <paths>]` passes when no tracked file outside
  this folder and `CHANGELOG.md` matches.
- **States.** A `pending` row prints its result and never fails the job; an
  `enforced` row fails the job. The pull request that fixes a violation
  flips its row to `enforced`, and may change its own row's `run` to name
  the test it writes. `checks/<id>.sh` belongs to its row, so that pull
  request may edit it too. A row turns `enforced` only when its `run`
  executes the check it names, never by searching for a name.
- **Configuration.** The runner fails before any row when `checks.toml` or
  `parked.toml` doesn't parse, or lacks one of its arrays.
- **Parked row**, `enforced`. `parked.toml` lists scenario modules parked
  while code moves, as `{ crate, module, restored_by }`; a parked module's
  `mod` line is removed from its `tests/api/main.rs`. The row fails when a
  file under any `tests/api/` folder is neither reached from `main.rs` nor
  in a parked module, or when an entry new against the base branch names an
  issue missing from `issues` in `checks.toml`.
- **Fresh row**, `pending`. It counts what the finished repo must not hold:
  a `TODO(#n)` naming an issue in `issues`, a skipped test, a parked entry,
  a `pending` row, a migration `up()` that alters, renames or drops a column
  or table, any `down()`, a top-level folder missing from
  `allowed_top_level`, and an identifier in code or a path with a whole
  word `legacy`, `compat`, `shim`, `deprecated` or `stub`, unless it is in
  `allowed_words`.

## Invariants

- Remove this folder and `.github/workflows/refactor.yml` together, once
  every row is `enforced` and passing and `parked.toml` is empty.
- A permanent file never refers to this folder; a code scaffold carries
  `TODO(#n)` instead, which the fresh row counts.
