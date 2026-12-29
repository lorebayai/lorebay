# Contribution

How a change lands: worktrees, pull requests, CI, reviews, landing and cleanup.
Applies to every change in the repo. Issues follow [issues.md](issues.md).

## Worktrees

- Every change happens in a git worktree at `.worktrees/<branch>`, branched
  from `origin/main`. The main checkout stays on `main`.
- Name the branch `<name>-dev`, where `<name>` is your short name, such as
  `fj`. While that branch name is in use, take the next `<name>-dev-<n>`.
- A name is in use when any of these commands lists it. Stale names in
  `git branch -a` and merged PRs in `gh pr list` don't count.

  ```bash
  git ls-remote --heads origin '<name>-dev' '<name>-dev-*'
  git branch --list '<name>-dev' '<name>-dev-*'
  git worktree list
  ```

- Never delete another agent's branch or worktree to free a name.
- Create the worktree, then copy the main checkout's gitignored env files
  into it:

  ```bash
  git fetch origin
  git worktree add --no-track -b "$BRANCH" ".worktrees/$BRANCH" origin/main
  git ls-files -z -o -i --exclude-standard | while IFS= read -r -d '' f; do
    case "$f" in .worktrees/*) continue ;; *.env|*.env.*) ;; *) continue ;; esac
    mkdir -p ".worktrees/$BRANCH/$(dirname "$f")"
    cp "$f" ".worktrees/$BRANCH/$f"
  done
  proto trust ".worktrees/$BRANCH/.prototools"
  ```

- For a UI change in a repo with a `skills-lock.json`, restore the agent
  skills it pins, from the worktree's root:
  `pnpm dlx skills@1.11.0 install --frozen-lockfile --agent claude-code codex`.
- Env files are never committed or printed. A missing value comes from the
  main checkout's env files, never from a guess.
- Push the branch the first time with `git push -u origin "$BRANCH"`.

## Pull requests

- Title: `<type>(<scope>): <outcome>`, where `<type>` is a Conventional
  Commits type and the optional `<scope>` names the project or topic:
  `feat(auth): verify access tokens in services`. A breaking change puts `!`
  after the type or scope, as Conventional Commits does.
- The title carries no issue number; the squash merge appends the PR number.
- The body fills in the sections of the repo's pull request template, when
  it has one, and opens with one intent line per linked issue:

  | Line | Intent |
  | --- | --- |
  | `Fixes #n` | Completes the issue; GitHub closes it on merge |
  | `Part of #n` | Partial work |
  | `Related to #n` | Context only |

- Open a PR ready for review, not as a draft.
- Build only what the change needs, by the simplest means: a manual step before
  a command, a command before a script, a script before a tool or workflow.
- Aim for a few hundred lines of business code per PR; tests and generated
  files don't count. Combine trivial related issues into one PR, with an intent
  line for each. An urgent fix doesn't wait for others.
- A small follow-up lands in the same PR. An issue takes at most three PRs.

## CI

- Before pushing, run only the fast checks: format, ESLint and type checks of
  what changed, Stylelint where the package has it, and the tests, stories and
  journeys the change adds or edits, by name, on SQLite if they can.
- CI runs the rest on each push and queued merge: Clippy, whole-project lint,
  builds, `deny` and the suites, on the databases
  [testing.md](../topics/testing.md#databases) sets. Run one of them locally
  only when changing it or reproducing its failure.
- Nightly (journeys, story sweep, renderer image, CodeQL) runs on `main` for a
  batch of merges, not per pull request; whoever starts it fixes its failures
  forward.
  Only a change to deployment images runs `image-smoke.yml` before landing.
- Push as soon as the fast checks pass, with every known fix in one push. A
  merge of `main` without conflicts needs no local check.
- Read and classify a CI failure before acting. Rerun unchanged code only for
  a runner or network failure, once, and only the failed job. A test that
  fails with no cause in the change is
  [deleted, not rerun](../topics/testing.md#flaky-and-failing-tests).
- Secrets stay out of logs, comments and commands, including while
  debugging CI.

## Reviews

- Codex reviews a PR when it is opened ready for review. A 👍 reaction with
  no new comments on the latest commit is its clean pass.
- Watch CI, Codex and human reviews until the PR lands or the user parks it.
- Before each follow-up push, read every new comment and the latest CI run,
  and fold the fixes you accept into that push.
- Verify a reviewer's claim before acting on it. Every comment ends in a
  change, with a reply confirming it, or in a reply explaining why it is
  wrong or out of scope.
- Reply to each inline thread on the thread itself, then resolve it.
  Top-level comments and review bodies cannot be resolved; reply to each.
  List unresolved threads with:

  ```bash
  gh api graphql -F owner='{owner}' -F name='{repo}' -F number=<N> -f query='
    query($owner: String!, $name: String!, $number: Int!) {
      repository(owner: $owner, name: $name) { pullRequest(number: $number) {
        reviewThreads(first: 100) { nodes { id isResolved path line } } } } }'
  ```

- A thread with an open objection stays unresolved; escalate in the thread.
- After pushing fixes for review feedback, comment `@codex review` once,
  after the last push of a burst.

## Landing

A PR lands when its acceptance criteria are met, every CI check is green, it
has one approving review and no review requests changes, and every comment is
answered and every thread resolved.

```bash
gh pr merge <N> --squash --body 'See the PR for scope and validation.'
```

- Never rebase or force-push a pushed branch. Resolve a conflict with
  `git merge origin/main -m "Merge origin/main"`. A PR merely behind lands as is.
- A Dependabot PR lands once its diff is read and CI is green; fix a red one.
- With a merge queue, the command queues the PR: CI tests it on the latest
  `main` and the PRs ahead of it, then GitHub merges it. Fix a PR that fails
  in the queue, then queue it again. Without a queue, it merges at once.
- Never pass `--delete-branch`: cleanup deletes the branch.
- `--admin` needs the user's grant for that PR. A grant never carries over
  to another PR.

## Cleanup

After your PR merges, clean up its worktree and branch from the main
checkout, every time:

```bash
git -C ".worktrees/$BRANCH" status --short
git fetch --prune origin
git pull --ff-only
git worktree remove ".worktrees/$BRANCH"
git branch -D "$BRANCH" # a squash-merged branch looks unmerged to git
git push origin --delete "$BRANCH" || true
```

- `status --short` must print nothing first. Removing the worktree deletes its
  ignored files, drafts included; what is worth keeping lands in the PR.
- Clean up only your own PR's worktree and branch, once
  `gh pr view <N> --json state` says `MERGED`; a queued PR can still drop out.
