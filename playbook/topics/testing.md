# Testing

When code gets a test, which level holds it, and when a test is deleted.
Imported by the `AGENTS.md` of every service and test suite, and of
`libs/rust/`.

A test earns its place by catching a bug. Remove a test that slows CI or
fails without a bug. Keep each suite smaller than the code it covers.

## When a change needs a test

A change needs a test when it adds or changes:

- who may see or do something. Each new read, list, search or link gets one
  test from another organization, answered as if the thing didn't exist;
- sign-in, sessions or credentials;
- money or usage limits;
- deletion or erasure of data;
- a migration;
- a new API operation: one success path, plus its main refusal when that
  refusal guards a rule above.

A bug fix in code with a test level needs one that fails before the fix, at
the level where the bug showed; UI, tooling and docs have none. Every other
change needs none: refactors, wording, configuration, wiring and a field added
to a response. Before adding a test, look for one that already guards the
rule. A pull request's test lines should stay below its other code lines.

## Levels

| Level | Holds | Lives in | Runs |
| --- | --- | --- | --- |
| Integration | A lib's rules, or a service's own behavior | The project's `tests/` folder | Pull request CI |
| E2E | That a user can reach a goal through the product | `tests/e2e/`, and a Host's own suite | Nightly |
| Unit | One intricate pure function | Beside the function (`tests/unit/` in Python) | Pull request CI |

Each rule is tested once, at the lowest level that can show it. A rule a lib
enforces is tested in the lib. A service tests only what it adds: routes,
credentials and error mapping, once per channel, not once per operation and
rule. A client tests only its own behavior, such as exit codes and retries.

## Integration tests

The project is a black box: its API is the only way in.

### Scenarios

- One test shows one behavior: one action and what follows from it. A second
  action that could fail alone is a second test.
- A test body stays within Clippy's function length limit, never silenced,
  and finishes within 5 seconds on CI unless nothing faster can show the rule.
  One that runs out of stack is badly designed: split or delete it.
- Assert what the contract promises about that action, read back through the
  API.

### Black box

- A service test starts the service through one start helper, which builds it
  through the same entry point as `main`, on a random port, and talks to it
  only over the network.
- A lib test calls only the lib's public API.
- In `services/daemon/tests/api/`, a module about agents, accounts or
  requests lives in that area's folder, which picks its CI part.
- Set up through the API. Write to the database directly only for state the
  API cannot create, such as an expired record.
- Databases and other stores are real: one container per run, a fresh
  database per test. Other services are fakes at the network boundary.
- Each test makes its own data, reads no process-global state and passes in
  any order and in parallel.
- Rust tests live in `tests/api/main.rs` with one module per area and the
  start helper in `tests/api/helpers.rs`. TypeScript: `tests/**/*.test.ts`.
  Python: `tests/integration/test_*.py`. Run with
  `moon run <project>:integration`.

### Databases

- A lib with tables or database code runs on SQLite and on Postgres: its
  queries, locks and visibility differ between them.
- A service that supports both runs on SQLite on each push, and on Postgres
  before it merges.
- A client, or a lib without either, runs on one.

### Stability

- Never sleep, and never wait for a real timeout of more than a second. Set a
  short lifetime in test configuration, use the test clock, or seed the
  expired record.
- On Postgres a committed write can be invisible to a log or derived read for
  a moment. Wait, with a deadline, until the thing you wrote is visible before
  reading what depends on it.
- A test passes on correct code however slow the machine is. Put no tight
  limit on real work, such as a start or a database, file or network call. A
  wait for a condition has a generous deadline, a minute or more, and its
  failure names what was missing. A short limit is only for a call the test
  itself holds.
- Never compare event positions, global counts or timestamps across writers.
- A race gets a test only after it caused a real bug, and the test forces the
  order with a gate. It never relies on timing.
- Never assert a complete inventory, such as every migration, table, column or
  route.

## What is never tested

- Code copied from another repo doesn't bring its tests; it gets those this
  doc requires.
- Wording no contract fixes, log lines, and private state.
- A library's or framework's behavior: routing, parsing, serialization.
- Mocks and wiring.
- Input validation field by field: one test per documented error.

## E2E tests

- A test is one journey: one user goal through the web, the CLI or MCP, in at
  most 60 lines of its own steps. Edge cases and error codes belong to
  integration tests.
- Journeys are TypeScript with Playwright Test. `@lorebay/e2e` holds the
  fixtures, page objects, flows and Core's journeys. A Host writes journeys
  only for flows only it has, and never rewrites a Core journey.
- A journey's title starts with the id of the story's area, then names its
  goal. It asserts what the user sees, with role, label and text locators and
  auto-waiting assertions, and fails on a content-security-policy violation.
- A journey reaches its server only through the Journey target, makes its own
  data and depends on no other journey. Where a stack backs the target, every
  dependency runs inside it. A missing capability runs the absent branch,
  which checks the documented refusal; a journey never branches on the Host.
- People sign in through the product, once per worker. No binary has a
  test-only sign-in.
- Nightly runs the journeys on Postgres with `moon run root:journeys`, and the
  story sweep with `moon run tests/e2e:story-sweep`, which opens every story
  in light, dark and, where tagged, right-to-left, and fails on overflow, a
  console error or an axe violation. Journeys run once, with no retry.
- In light, the sweep also opens a story's menus and disclosures and fails on
  a layout fault that
  [layout-baseline.json](../../tests/e2e/src/stories/layout-baseline.json)
  does not list. A change may remove entries from that file; it adds one only
  for a renamed story or trigger label.
- Full runs happen on `main` for a batch of merges; whoever starts one finds
  the pull request each failure belongs to.

## Unit tests

Rust unit tests live only in the crates the [`unit` job](../../.github/workflows/pull-request.yml) names.

The default is zero. A function gets one only when it is pure, its logic has
many input cases, such as a parser, a calculation or a permission rule, and
integration tests would need one scenario per case. It gets one table-driven
test: in Rust a `#[cfg(test)] mod tests` at the bottom of its file, in
TypeScript `<file>.test.ts` beside it, in Python
`tests/unit/test_<module>.py`.

## Names

`<operation>_<outcome>[_when_<condition>]`, without articles:
`create_story_returns_already_exists_when_slug_is_taken`. Python adds
`test_`; TypeScript titles use the same words with spaces.

## Flaky and failing tests

- A test that fails with no cause in the change under test is deleted, in a
  commit of its own, on its first such failure. It is not rerun until green,
  retried, ignored or given a longer timeout.
- When it was the only guard of a rule under
  [When a change needs a test](#when-a-change-needs-a-test), the pull request
  that deletes it adds the smallest stable test of that rule.
- A failed journey is the exception: it is neither rerun nor deleted before
  someone says whether the page or the test is wrong. A wrong page is a bug.
- A wrong test, or one that asserts what the design no longer says, is
  deleted, never updated. If the rule still needs a test, write a new one.

## Review

A reviewer asks of every new or changed test:

1. Which rule does it guard, and does anything else already guard it?
2. Would it fail if that rule broke?
3. Can it fail on correct code: time, order, visibility, inventory, size?

No answer to 1 or 2, or yes to 3, means the test goes.
