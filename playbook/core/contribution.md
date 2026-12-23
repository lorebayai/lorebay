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

- Never delete another agent's branch or worktree to free a name; take the
  next number instead.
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

## CI

- Before pushing, run only the fast checks for what the change touches:
  format, lint (Clippy with `-D warnings`), type checks, and tests the change
  adds or edits, run by name.
- On each pull request push and queued merge, CI runs `format`, `lint`,
  `typecheck`, `build`, `unit`, `deny`, and integration suites on SQLite and
  Postgres. Run those full checks locally only when changing the check or
  reproducing a CI failure.
- Nightly runs E2E journeys, the Storybook sweep and `renderer-image`, which
  tests the renderer's full image build. Deployment images build and smoke in
  the manual `image-smoke.yml` workflow and releases.
- For changes covered only by nightly or manual workflows (Storybook stories,
  E2E sweeps or deployment images), run the affected check locally or trigger
  its manual workflow, and require it to pass before landing.
- Push as soon as the fast checks pass; reviews run while CI does.
- After a rebase without conflicts, skip local checks; CI checks the new head.
- Batch every known fix before the next push.
- On a CI failure, read and classify it before rerunning. Rerun unchanged code
  at most once, and only the failed job; any further run needs a fix or new
  evidence. A passing rerun does not erase the failure.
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

A PR lands when:

- its acceptance criteria are met;
- every CI check is green;
- it has one approving review, and no review requests changes;
- every comment is answered and every thread resolved.

```bash
gh pr merge <N> --squash --body 'See the PR for scope and validation.'
```

- Rebase only to resolve a conflict. A PR merely behind `main` merges as it is.
- With a merge queue, the command queues the PR: CI tests it on the latest
  `main` and the PRs ahead of it, then GitHub merges it. Fix a PR that fails
  in the queue, then queue it again. The queue refuses `--delete-branch`.
- Without a queue, the command merges at once. Leave out `--delete-branch`
  while a worktree uses the branch; cleanup deletes it.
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
git branch -D "$BRANCH"
git push origin --delete "$BRANCH" || true
```

- `status --short` must print nothing before the worktree is removed.
- Removing the worktree deletes its ignored files, drafts included. Copy
  nothing from it into the main checkout; anything worth keeping lands in the
  PR, as a doc or as code.
- `git branch -D` is expected: a squash-merged branch looks unmerged to git.
- Clean up only the worktree and branch of the PR you merged.
