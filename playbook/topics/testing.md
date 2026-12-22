# Testing

How backend code and the product are tested: the three test levels, what
each one verifies, and where its tests live. Imported by the `AGENTS.md` of
every service and test suite, and of `libs/rust/`.

## Levels

| Level | Verifies | Lives in | Runs |
| --- | --- | --- | --- |
| Integration | One service's contract through its API, or one lib's contract through its public API | The project's `tests/` folder | Pull request CI, when the project is affected |
| E2E | Product features, across the full stack | `tests/e2e/`, and a Host's own suite for flows only it has | Nightly |
| Unit | One intricate pure function | Per language, see [Unit tests](#unit-tests) | Pull request CI, when affected |

- Integration tests are the level for backend behavior. Unit tests are a rare
  exception with their own bar.
- Write the fewest tests that verify the contract or the feature. Every test
  is code that must be maintained for as long as it exists.
- Coverage is never a target, a gate or a reason to add a test.
- Tests that come with code copied from another repo are never copied. The
  copied code gets the tests this doc requires, written fresh.
- Name a test `<operation>_<outcome>[_when_<condition>]`, without articles.
  The operation is the API call, lib item or user goal under test; the
  outcome is a present-tense verb phrase; `_when_` adds the condition only
  when one matters: `create_story_returns_already_exists_when_slug_is_taken`.
  Python adds pytest's `test_` prefix, and TypeScript titles use the same
  words separated by spaces.

## Integration tests

An integration test verifies a service or a lib as a **black box**: the
project is the unit, and its API is the only way in. For a service that is
its network API; for a lib, its public API.

### Scenarios

Each integration test is one **scenario**: the calls a real client makes to
reach one outcome the contract promises, whether requests to a service or
calls into a lib.

- A scenario verifies one promise of the contract: a success path, a
  documented rejection with its error code, an emitted event or an
  authorization boundary.
- A scenario asserts the whole observable outcome: the response or returned
  value, the state read back through the API, and the events emitted.
- Input validation gets one scenario per error the contract documents, not
  one per field or rule.
- Before adding a scenario, look for one that already passes through the
  behavior, and extend its assertions instead.
- A test of one function, one field or one rule in isolation, or of framework
  behavior such as routing, request parsing or a health check, is a unit test
  in disguise. Fold the check into a scenario, or leave it out.

### Black box

- A service test starts the service through one start helper, which builds
  the service through the same entry point as `main`, with test
  configuration, on a random port. Only the start helper imports from the
  service.
- A service test talks to the service only over the network, as its callers
  do: with the clients generated from `proto/`, or, for an edge service, over
  its client-facing protocol.
- A lib test simulates how other projects use the lib: it calls only the
  lib's public API, as a consumer would. The lib makes nothing public only
  for its tests.
- Set up state through the API, and read results back through the API. A test
  may write to the database directly only for state the API cannot create,
  such as an expired record.
- Server databases run as real containers through Testcontainers, or as a
  fresh SQLite file, and other stores as real containers: one container per
  test run and a fresh database for each test.
- Other Lorebay services and third-party services are fakes at the network
  boundary: a server the test controls, such as a fake signing-key endpoint
  for auth tokens.
- Each test stands alone: it creates its own data, never reads or changes
  process-global state such as environment variables or the current
  directory, and passes in any order and in parallel. Code under test takes
  such inputs explicitly.
- A lib's scenarios cover what it promises every consumer. Services that use
  the lib still verify it through their own scenarios.

### Regression tests

Every backend bug fix adds a scenario that fails before the fix and passes
after it, in the service or lib where the bug showed. Regression tests exist
only at this level.

### Layout

| Language | Integration tests |
| --- | --- |
| Rust | `tests/api/main.rs`, with one module per area of the API and the start helper in `tests/api/helpers.rs`, so all of them build as one test binary. The service is a library crate with a thin `src/main.rs`, so the start helper can build it. A lib uses the same `tests/api/` binary, without a start helper. |
| TypeScript | `tests/**/*.test.ts`, as their own Vitest project |
| Python | `tests/integration/test_*.py`, run by pytest |

Run them with `moon run <project>:integration`. Those that use stores need
Docker.

In `services/daemon/tests/api/`, a test module about agents, accounts, or
requests lives in `agents/`, `accounts/`, or `requests/`.

## E2E tests

An E2E test verifies a **product feature** across the full stack, through the
web, the CLI or MCP.

- Each test is one **journey**: a user goal from start to finish, such as
  signing up and publishing a first story.
- Every journey is TypeScript with Playwright Test. `@lorebay/e2e` holds the
  fixtures, page objects, flows and journeys: a journey drives each page
  through its page object and reuses a flow for steps other journeys share.
- A journey's title starts with the id of the story's area, then names its
  goal, such as `core/spaces/tasks: Claim planned work without colliding`.
- A journey lives once, beside the code it tests. Core's and every Common
  flow's journeys live in `@lorebay/e2e`, in `tests/e2e/`. A Host writes
  journeys only for flows only it has, in its own suite, which extends
  `@lorebay/e2e`; it must not rewrite a Core journey.
- A journey asserts what the user sees, with role, label and text locators
  and Playwright's auto-waiting assertions (`await expect(...)`).
- A journey fails when any page it opens reports a content-security-policy
  violation.
- Contract details, such as error codes and edge cases, belong to integration
  tests. A journey verifies that the feature works for the user.
- A journey reaches its server only through the Journey target its Host
  gives, which makes the org and the people the journey asks for; the
  journey reads everything else from discovery. It makes its own data in
  that org and depends on no other journey.
- A journey runs against any running server its Journey target reaches.
  Where a stack backs the target, every dependency runs inside it,
  third-party services as their local images or as fakes.
- A journey needs the capabilities and released surfaces it uses, and runs
  its absent branch, which checks the documented refusal, where one is
  missing. It never branches on which Host serves it. The reporter lists
  every absent branch with its capability, and fails the run when the target
  expects a capability discovery doesn't list.
- People sign in through the product: the sign-in page, the CLI's sign-in
  confirmed on the CLI code page, and the consent page. Each person signs in
  once per worker, and later journeys reuse that browser state and CLI home;
  only journeys about signing in start signed out. No binary has a test-only
  sign-in.
- A Host's suite builds its config with `coreConfig({ core, host, specs })`:
  project `core` runs `@lorebay/e2e`'s journeys against the `core` target,
  and project `host` runs the Host's own journeys in `specs` against `host`.
- A nightly workflow runs the journeys against `lorebayd` with
  `@lorebay/app` on Postgres, the host-page journeys, and the story sweep.
  The journeys run with `moon run root:journeys`, a root-project task that
  builds `lorebayd`, the CLI and `@lorebay/app` first, so a Host's moon
  workspace can list `tests/e2e` without them. Their moon tasks set
  `runInCI: false`, which keeps them out of pull request CI.
- `@lorebay/e2e` also holds the story sweep, which opens every story of the
  `@lorebay/ui` and `@lorebay/web` Storybooks in Chromium, in the light and
  dark themes and right-to-left for stories tagged `rtl`, and fails on
  horizontal overflow, a console error or an axe
  violation. It also checks that right-to-left styles follow `dir` in the
  built CSS. Its moon task builds both Storybooks and also sets
  `runInCI: false`; run it by hand with `moon run tests/e2e:story-sweep`.
- A journey runs once, with no retry, and keeps a trace when it fails. A
  journey that fails with no cause in the change it runs on is flaky; delete
  it in a commit of its own.

## Unit tests

The default number of unit tests in a change is **zero**. Backend behavior is
verified by integration scenarios, including the behavior of the change you
just made.

A unit test is allowed only for a function that meets all three conditions:

1. It is pure: no I/O, database, network, clock or randomness, and testing it
   needs no mock, stub or fake.
2. Its logic is intricate, with many input cases: a parser, a calculation, a
   state machine or a permission rule.
3. Integration scenarios could reach those cases only with one scenario per
   case.

- When in doubt, write a scenario, or nothing.
- A qualifying function gets one table-driven test, with each input case as a
  row.

| Language | Unit tests |
| --- | --- |
| Rust | A `#[cfg(test)] mod tests` at the bottom of the file it tests |
| TypeScript | `<file>.test.ts` beside `<file>.ts` |
| Python | `tests/unit/test_<module>.py`, with the code under `src/` and pytest's `importlib` import mode |

Run them with `moon run <project>:test`.
