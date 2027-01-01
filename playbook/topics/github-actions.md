# GitHub Actions

How workflows and composite actions under `.github/` are written and pinned.
Imported by `.github/AGENTS.md`.

## Steps

- Every step, including a `uses:` step, has a `name` of two or three
  capitalized words, such as `Checkout Repo` or `Run Repo Checks`.
- A `run:` command fits on one line. Logic that needs more is a moon task or
  a script, which the step calls.
- A step sets environment variables in its `env:` mapping, never with
  `export`, `env` or a `VAR=value` prefix in the command.

```yaml
- name: Verify Action Lockfile
  env:
    GH_TOKEN: ${{ github.token }}
  run: gh actions-lock --verify
```

## Pinning

- `.github/workflows/actions.lock` pins every action, and every action those
  actions use, to a commit. Regenerate it with `gh actions-lock` after
  changing a `uses:` reference or adding a workflow, and commit it with that
  change. It is never edited by hand.
- Workflows reference actions by full version tag, such as
  `actions/checkout@v4.2.2`. The lockfile holds the commit.
- A reusable workflow in another repository called with `jobs.<job_id>.uses`
  is pinned by full commit SHA, with its version in a trailing comment, because
  the lockfile does not cover it.
- Local actions in `.github/actions/` and same-repository reusable workflows
  called as `$/.github/workflows/<file>` take no version. A tracked link that
  leads outside the tracked files needs `export-ignore` in `.gitattributes`.
- Dependabot updates actions and their lockfile entries in the same PR.

## Cargo cache

- `cargo-cache.yml` warms the shared compiled dependency cache on `main`
  using `Swatinem/rust-cache` with third-party dependencies only. It sets
  `cancel-in-progress: false` so a push never cancels a run saving a new key.
- Jobs that share the cache use `$/.github/actions/setup-rust`, which runs
  `bash ci/rust-toolchain.sh` with one `shared-key` and `cache-directories`,
  and declare the same `CARGO*` profile variables. Bump `shared-key` when
  `Cargo.toml` changes `[profile]` or `[workspace.dependencies]` features, or
  when the seeded commands in `cargo-cache.yml` change.
- `cargo-cache.yml` builds into an empty `target/` when its key changes, so a
  new entry holds no builds of replaced versions.
- `renderer-cache.yml` keeps the renderer image's BuildKit cache warm.
- A pull request's renderer tests put the binary `build-rust` built into the
  image, unless it changes the renderer's `Dockerfile` or ignore file.
  Nightly's `renderer-image` builds the whole image.

## Runs

- Each workflow runs from one automatic trigger, except that the workflow
  with the required checks runs from `pull_request` and `merge_group`, or the
  merge queue waits for them forever. The same commits never run one workflow
  from both `push` and `pull_request`.
- Each workflow sets a `concurrency` group, so a new push to a PR cancels
  the run it supersedes:

  ```yaml
  concurrency:
    group: ${{ github.workflow }}-${{ github.ref }}
    cancel-in-progress: ${{ github.event_name == 'pull_request' }}
  ```

- A new check joins an existing suite, such as a moon task, so it covers
  future files and cases. A workflow step exists only for validation that
  runs on every change or in the nightly run.

## Jobs

- A job is named for its suite, short and lowercase (`unit`); a part is `suite
  (part)`, such as `integration (daemon-agents)`.
- `.moon/ci-jobs.toml` lists the parts, each crates or one or more product
  area folders. Parts take about the same time: when one is over 13 minutes on
  a warm cache, move one area into a folder and give it a line, and join parts
  that take seconds.
- A job with nothing to do ends before it installs a toolchain or restores a
  cache.
- Only `ci` gathers results; the one job that exists for others is
  `build-rust`, which compiles the Rust test binaries and programs the test
  jobs run.
- Every job sets `timeout-minutes` to about twice its usual time, rounded to 5
  and at least 10, so a stuck run stops soon.
