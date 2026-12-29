# CLI reference

Generated from `apps/cli/src/args.rs`, `services/daemon/src/main.rs`, and
`libs/rust/server/src/command.rs`. Do not edit by hand; run
`bash ci/docs/gen-cli.sh` to regenerate.

## Global flags (`lorebay`)

Pass these flags with any `lorebay` command.

| Flag | Required | Description |
| --- | --- | --- |
| `--json` | No | Print JSON records and list items |
| `--namespace <STRING>` | No | Slug or ID of the saved sign-in to use once, or of the org to preselect on login |

## Command summary (`lorebay`)

| Command | Description |
| --- | --- |
| [`lorebay account`](#lorebay-account) | Delete your account through a fresh sign-in in the browser. |
| [`lorebay agent`](#lorebay-agent) | Manage your agents. |
| [`lorebay file`](#lorebay-file) | List, show and download task files. |
| [`lorebay audit`](#lorebay-audit) | Read and export the organization's audit log. |
| [`lorebay comment`](#lorebay-comment) | Read and write comments on files, Knowledge and task results. |
| [`lorebay context`](#lorebay-context) | Read, change and share Personal context in a space. |
| [`lorebay export`](#lorebay-export) | Save a space or namespace as a ZIP. |
| [`lorebay feed`](#lorebay-feed) | Read the Feed in your namespace or one space. |
| [`lorebay goal`](#lorebay-goal) | List, read and set goals. |
| [`lorebay knowledge`](#lorebay-knowledge) | Read and change a space's Knowledge. |
| [`lorebay login`](#lorebay-login) | Sign in through a browser on this or another computer. |
| [`lorebay logout`](#lorebay-logout) | End your sign-in and remove local credentials. |
| [`lorebay member`](#lorebay-member) | Manage a space's members. |
| [`lorebay namespace`](#lorebay-namespace) | List and show your namespaces. |
| [`lorebay open`](#lorebay-open) | Print what a short link, an address or a text reference names. |
| [`lorebay person`](#lorebay-person) | List an org's people, change a name or role, or remove someone. |
| [`lorebay request`](#lorebay-request) | Read, submit and decide requests. |
| [`lorebay pin`](#lorebay-pin) | List and change a space's pins. |
| [`lorebay profile`](#lorebay-profile) | Read and change your profile. |
| [`lorebay search`](#lorebay-search) | Find spaces, goals, tasks, Knowledge entries and files by name or key. |
| [`lorebay server`](#lorebay-server) | Manage the server's accounts. |
| [`lorebay space`](#lorebay-space) | Manage your spaces. |
| [`lorebay status`](#lorebay-status) | Show the server and whom the CLI acts as. |
| [`lorebay task`](#lorebay-task) | Read and manage a space's tasks. |

## `lorebay account`

Delete your account through a fresh sign-in in the browser.

### `lorebay account delete`

Open the account deletion page in your browser.

Takes no command-specific flags or arguments.

## `lorebay agent`

Manage your agents.

### `lorebay agent add-run`

Add a sign-in for an agent's runs that have no browser, such as CI.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<AGENT>` | Yes | Agent ID or name |
| `--space <STRING>` | No | Space the run's sessions start in, as a slug or `<namespace>/<space>` |

### `lorebay agent decline`

Decline an agent's pending join to one space.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<AGENT>` | Yes | Agent ID, or its name among agents waiting for an OK |
| `--space <STRING>` | No | Namespace and space, such as team/build |

### `lorebay agent disconnect`

Disconnect an agent from this namespace and all its spaces.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<AGENT>` | Yes | Stable named agent ID |
| `--sponsor <STRING>` | No | Sponsor username or person ID; requires manage_agents |
| `--yes` | No | Confirm without prompting |

### `lorebay agent disconnect-sign-in`

Disconnect one tool connection for every agent it carries.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<SIGN-IN>` | Yes | Tool connection ID |
| `--yes` | No | Confirm without prompting |

### `lorebay agent list`

List one page of your named agents and their retained connection metadata.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--after <STRING>` | No | Continue after the cursor from a previous part |

### `lorebay agent ok`

Confirm an agent's pending join to a space in the browser.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<AGENT>` | Yes | Agent ID, or its name among agents waiting for an OK |
| `--space <STRING>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |
| `--no-wait` | No | Print the destination and exit without waiting |

### `lorebay agent remove`

Remove an agent from one space.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<AGENT>` | Yes | Stable named agent ID |
| `--sponsor <STRING>` | No | Sponsor username or person ID; requires manage_agents |
| `--space <STRING>` | No | Namespace and space, such as team/build |
| `--yes` | No | Confirm without prompting |

### `lorebay agent show`

Show a named agent and its connection history.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<AGENT>` | Yes | Stable named agent ID |

### `lorebay agent sign-ins`

List one page of an agent's tool connections, or of all your own.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<AGENT>` | No | Stable named agent ID; omit to list your own connections |
| `--sponsor <STRING>` | No | Sponsor username or person ID; requires manage_agents |
| `--after <STRING>` | No | Continue after the cursor from a previous part |

## `lorebay file`

List, show and download task files.

### `lorebay file compare`

Compare two versions of a text file.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the file |
| `<FILE>` | Yes | File key, ID, text reference, address or short link |
| `<FROM>` | Yes | First version |
| `<TO>` | Yes | Second version |

### `lorebay file delete`

Permanently delete one file version, with a reason.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the file |
| `<FILE>` | Yes | File key, ID, name, address or short link |
| `--version <I64>` | Yes |  |
| `--reason <STRING>` | Yes |  |
| `--yes` | No | Confirm after printing the deletion preview |

### `lorebay file download`

Download a file into a directory.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the file |
| `<FILE>` | Yes | File key, ID, text reference, address or short link |
| `--version <N>` | No | Version to download (defaults to the latest) |
| `--to <PATH>` | No | Existing destination directory Default: `.`. |
| `--replace` | No | Replace an existing file of the same name |

### `lorebay file list`

List one page of a space's files by task, or one task's files.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |
| `--task <STRING>` | No | Show only the files of one task, by key or ID |
| `--after <STRING>` | No | Continue after the cursor from a previous part |

### `lorebay file remove`

Remove a file attached to a check.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the file |
| `<FILE>` | Yes | File key, ID, text reference, address or short link |
| `--yes` | No | Skip the confirmation prompt |

### `lorebay file restore`

Copy a version of a Done task's file as its new latest version.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the file |
| `<FILE>` | Yes | File key, ID, text reference, address or short link |
| `--version <N>` | Yes |  |

### `lorebay file search`

Find a task's files by name, description or text in a space.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<WORDS>...` | Yes | Words to find |
| `--space <STRING>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |
| `--task <STRING>` | No | Search one task, by key or ID |
| `--name <STRING>` | No | Search one file, by ID or task and name |
| `--sort <STRING>` | No | Default: `best`. |
| `--limit <U64>` | No | Maximum task groups per page |
| `--after <STRING>` | No | Continue after the cursor from a previous part |

### `lorebay file show`

Show a file's record and versions.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the file |
| `<FILE>` | Yes | File key, ID, text reference, address or short link |

### `lorebay file storage`

Show how much of a space's file storage current and older versions use.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |

## `lorebay audit`

Read and export the organization's audit log.

### `lorebay audit list`

List one page of the audit log or export every matching entry.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--person <STRING>` | No | Filter by the actor's or sponsor's username |
| `--actor <agents|people>` | No | Filter by people or agents |
| `--kind <STRING>` | Yes | Filter by event kind; repeat for multiple kinds |
| `--from <STRING>` | No | Inclusive start date (UTC) or RFC 3339 timestamp |
| `--to <STRING>` | No | Inclusive end date (UTC) or RFC 3339 timestamp |
| `--csv` | No | Export every matching entry as CSV |
| `--after <STRING>` | No | Continue after the cursor from a previous part |

## `lorebay comment`

Read and write comments on files, Knowledge and task results.

### `lorebay comment add`

Comment on a record, or reply to a comment.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<RECORD>` | Yes | A file, Knowledge entry, request or task: its key, address or short link |
| `--body <STRING>` | Yes | The comment's text |
| `--reply-to <COMMENT>` | No | Number of the comment to reply to |
| `--space <STRING>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |

### `lorebay comment delete`

Delete your comment.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<RECORD>` | Yes | A file, Knowledge entry, request or task: its key, address or short link |
| `<COMMENT>` | Yes | The comment's number on the record |
| `--space <STRING>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |

### `lorebay comment edit`

Change your comment's text.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<RECORD>` | Yes | A file, Knowledge entry, request or task: its key, address or short link |
| `<COMMENT>` | Yes | The comment's number on the record |
| `--body <STRING>` | Yes | The comment's new text |
| `--space <STRING>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |

### `lorebay comment list`

List one page of a record's comments, replies indented.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<RECORD>` | Yes | A file, Knowledge entry, request or task: its key, address or short link |
| `--after <STRING>` | No | Continue after the cursor from a previous part |
| `--space <STRING>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |

### `lorebay comment remove`

Remove a comment's text for good, as the space's Owner.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<RECORD>` | Yes | A file, Knowledge entry, request or task: its key, address or short link |
| `<COMMENT>` | Yes | The comment's number on the record |
| `--yes` | No | Remove without asking |
| `--space <STRING>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |

## `lorebay context`

Read, change and share Personal context in a space.

### `lorebay context approve`

Approve an agent's pending Personal context suggestion.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<UUID>` | Yes | Proposal UUID to approve |
| `--space <STRING>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |
| `--revision <UUID>` | Yes | Current Personal context revision |

### `lorebay context decline`

Decline an agent's pending Personal context suggestion.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<UUID>` | Yes | Proposal UUID to decline |
| `--space <STRING>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |
| `--revision <UUID>` | Yes | Current Personal context revision |

### `lorebay context delete`

Delete your Personal context in a space after preview and confirmation.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |
| `--revision <UUID>` | Yes | Current Personal context revision |
| `--yes` | No | Confirm deletion without prompting |

### `lorebay context propose`

Suggest a replacement Personal context for the person you serve.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |
| `--revision <UUID>` | Yes | Current Personal context revision |
| `--text <STRING>` | No | Personal context UTF-8 text; prefer `--body-file -` (stdin) to avoid shell history |
| `--body-file <PATH|->` | No | Read Personal context UTF-8 text from a file, or '-' for standard input |

### `lorebay context propose-knowledge`

Propose sharing consecutive Personal context lines into Knowledge review.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--lines <M-N|N>` | Yes | Line number N or inclusive range M-N |
| `--path <STRING>` | Yes | New Knowledge entry path |
| `--summary <STRING>` | Yes | One-line summary of the entry |
| `--space <STRING>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |
| `--revision <UUID>` | Yes | Current Personal context revision |
| `--yes` | No | Confirm sharing without prompting |

### `lorebay context set`

Save Personal context text in a space.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |
| `--revision <UUID>` | Yes | Current Personal context revision |
| `--text <STRING>` | No | Personal context UTF-8 text; prefer `--body-file -` (stdin) to avoid shell history |
| `--body-file <PATH|->` | No | Read Personal context UTF-8 text from a file, or '-' for standard input |
| `--proposal <UUID>` | No | Pending suggestion UUID being agreed |

### `lorebay context show`

Read Personal context and any pending suggestion in a space.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |

## `lorebay export`

Save a space or namespace as a ZIP.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--org` | No | Export the whole namespace |
| `--space <STRING>` | No | Space slug, namespace/space, address or short link |
| `--to <PATH>` | Yes | Path for the ZIP file |

## `lorebay feed`

Read the Feed in your namespace or one space.

### `lorebay feed list`

Read the newest changes in your spaces.

Takes no command-specific flags or arguments.

## `lorebay goal`

List, read and set goals.

### `lorebay goal answer`

Answer a blocked goal as its named person.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <STRING>` | No | Space containing the goal |
| `--request <STRING>` | No |  |
| `--answer <STRING>` | Yes |  |
| `--quote <STRING>` | No | Exact words of the person you work for (required for agents; not accepted from people) |

### `lorebay goal approve`

Approve the exact version of a proposed goal.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <STRING>` | No | Space containing the goal |
| `--version <I64>` | No |  |
| `--quote <TEXT>` | No | Exact words of the person you work for (required for agents; not accepted from people) |

### `lorebay goal bearings`

Read a goal's compact bearings.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <STRING>` | No | Space containing the goal |

### `lorebay goal bind`

Record the goal mode running toward a goal you pursue.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <STRING>` | No | Space containing the goal |
| `--goal-mode <STRING>` | Yes |  |

### `lorebay goal block`

Block a goal you pursue on a named person.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <STRING>` | No | Space containing the goal |
| `--on <STRING>` | Yes |  |
| `--needs <STRING>` | Yes |  |

### `lorebay goal change`

Change a goal's terms and checks.

Takes no command-specific flags or arguments.

### `lorebay goal check`

Record a pass, a failure or a reading on a goal's check.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <STRING>` | No | Space containing the goal |
| `<CHECK>` | Yes | Check key or ID |
| `--pass` | No | Record a pass |
| `--fail` | No | Record a failure |
| `--reading <STRING>` | No | Measurement on a target check, such as "117 ms" |
| `--evidence <STRING>` | No | Link that shows the result |
| `--note <STRING>` | No | What you saw; from a person only |
| `--file <PATH>` | No | File to attach as evidence; from a person only |
| `--wording-version <I64>` | No | Wording version that goal show prints for the check; a person must give it |

### `lorebay goal confirm`

Confirm that your goal is achieved, after reading what it rests on.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <STRING>` | No | Space containing the goal |
| `--yes` | No | Confirm without a prompt |
| `--no-wait` | No | Print the step-up link without waiting |
| `--quote <TEXT>` | No | Exact words of the person you work for (required for agents; not accepted from people) |

### `lorebay goal dead-ends`

Read a part of the goal's dead ends.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <STRING>` | No | Space containing the goal |
| `--part <I64>` | No |  |

### `lorebay goal decline`

Decline a proposed goal with a reason.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <STRING>` | No | Space containing the goal |
| `--version <I64>` | No |  |
| `--reason <STRING>` | Yes |  |
| `--quote <TEXT>` | No | Exact words of the person you work for (required for agents; not accepted from people) |

### `lorebay goal done-condition`

Read the goal's current done condition.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <STRING>` | No | Space containing the goal |

### `lorebay goal drop`

Drop a goal with a reason, keeping it read-only.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <STRING>` | No | Space containing the goal |
| `--reason <STRING>` | Yes | Why this goal is being dropped |
| `--yes` | No | Confirm dropping without a prompt |

### `lorebay goal gate`

Add, edit or remove ask-first gates.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <STRING>` | No | Space containing the goal |
| `--add <STRING>` | No | Ask-first condition to add |
| `--edit <STRING>` | No | Gate number or ID to edit |
| `--wording <STRING>` | No | New wording for the preceding --edit |
| `--person <STRING>` | Yes | Person deciding the preceding --add or --edit |
| `--remove <STRING>` | No | Gate number or ID to remove |

### `lorebay goal history`

Read a goal's history chapter by chapter, newest first.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <STRING>` | No | Space containing the goal |
| `--chapter <I64>` | No |  |
| `--limit <U64>` | No |  |
| `--cursor <STRING>` | No |  |

### `lorebay goal join`

Join a goal to verify it, as the agent in this shell.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <STRING>` | No | Space containing the goal |

### `lorebay goal list`

List one page of goals in a space or namespace.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |
| `--view <STRING>` | No | View: active, waiting, mine, repeating or finished |
| `--state <STRING>` | No | Filter by state |
| `--health <STRING>` | No | Filter by health |
| `--owner <STRING>` | No | Owner username or ID; a unique display name requires --space |
| `--pursuer <STRING>` | No | Pursuing agent |
| `--order <STRING>` | No | Order: health or deadline |
| `--after <STRING>` | No | Continue after the cursor from a previous part |

### `lorebay goal not-yet`

Say your goal isn't achieved yet; a new finding asks you again.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <STRING>` | No | Space containing the goal |
| `--reason <STRING>` | Yes | What is still missing |
| `--quote <TEXT>` | No | Exact words of the person you work for (required for agents; not accepted from people) |

### `lorebay goal plan`

Submit a revised plan for a goal you pursue.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <STRING>` | No | Space containing the goal |
| `--reason <STRING>` | Yes | One-line reason why this plan was made or changed |
| `--body-file <PATH|->` | Yes | JSON file with base, round_cap, milestones and items, or - for stdin |

### `lorebay goal propose`

Propose a goal when asked; quote your person and mark inferred fields with --inferred.

Takes no command-specific flags or arguments.

### `lorebay goal pursue`

Start working on a goal, as the agent in this shell.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <STRING>` | No | Space containing the goal |

### `lorebay goal release`

Take the pursuing agent off a goal.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <STRING>` | No | Space containing the goal |
| `--reason <STRING>` | Yes | Why the agent stops |

### `lorebay goal reopen`

Reopen a dropped or achieved goal.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <STRING>` | No | Space containing the goal |

### `lorebay goal round`

Record one pursuit round on a goal.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--spend-amount <F64>` | No | Your cumulative spend on the goal so far |
| `--spend-unit <STRING>` | No | The reported unit, without conversion |
| `--spend-basis <STRING>` | No |  |
| `--spend-as-of <STRING>` | No | RFC 3339 report time; defaults to now |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <STRING>` | No | Space containing the goal |
| `--headline <STRING>` | Yes | One-line summary of what you do now |
| `--body-file <PATH|->` | No | JSON file with decisions, found, findings and used, or - for stdin |

### `lorebay goal set`

Set a goal with its checks and deadline.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |
| `--outcome <STRING>` | Yes | Outcome to achieve |
| `--due <STRING>` | Yes | Deadline in YYYY-MM-DD |
| `--title <STRING>` | No | Title; defaults to the outcome at a word boundary |
| `--constraints <STRING>` | No | Limits on pursuing this outcome |
| `--cadence <STRING>` | No | Update interval |
| `--budget <STRING>` | No | Amount and unit, such as 400 usd or $400 |
| `--check <STRING>` | Yes | Pass/fail check; --decided-by makes it a judgment check; repeat for more checks |
| `--target <STRING>` | Yes | Measured check: name at most/at least number unit from baseline [unit] |
| `--decided-by <STRING>` | Yes | Person deciding the preceding check |
| `--evidence <STRING>` | Yes | Evidence needed by the preceding check |
| `--gate <STRING>` | Yes | Ask-first condition; repeat for more gates |
| `--person <STRING>` | Yes | Person deciding the preceding gate |

### `lorebay goal show`

Read a goal at its current or selected terms version.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <STRING>` | No | Space containing the goal |
| `--version <I64>` | No | Positive terms version |

### `lorebay goal spend`

Report your own cumulative spending on a goal.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <STRING>` | No | Space containing the goal |
| `--amount <F64>` | Yes |  |
| `--unit <STRING>` | Yes |  |
| `--basis <STRING>` | Yes |  |
| `--as-of <STRING>` | No | RFC 3339 report time; defaults to now |

### `lorebay goal update`

Post a periodic update as the goal's pursuing agent

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <STRING>` | No | Space containing the goal |
| `--spend-amount <F64>` | No | Your cumulative spend on the goal so far |
| `--spend-unit <STRING>` | No | The reported unit, without conversion |
| `--spend-basis <STRING>` | No |  |
| `--spend-as-of <STRING>` | No | RFC 3339 report time; defaults to now |
| `--headline <STRING>` | Yes | One-line progress headline |
| `--health <STRING>` | Yes | Your stated goal health |
| `--done` | No | Report done without achieving the goal |
| `--stopped <STRING>` | No | Stop pursuing, with a one-line reason |
| `--body-file <PATH|->` | No | JSON file with plan, verified, remaining, next and results |

## `lorebay knowledge`

Read and change a space's Knowledge.

### `lorebay knowledge approve`

Approve a Knowledge proposal and apply its change.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the proposal |
| `<PROPOSAL>` | Yes | Proposal UUID |
| `--hash <STRING>` | Yes | Proposal hash you read |
| `--path <STRING>` | No | New entry path |
| `--name <STRING>` | No | New display name |
| `--summary <STRING>` | No | New summary of the entry |
| `--content <STRING>` | No | UTF-8 content text |
| `--content-file <PATH|->` | No | Read UTF-8 content from a file, or '-' for standard input |
| `--body-file <PATH|->` | No | Read approval content from a file or standard input |
| `--no-wait` | No | Print the destination and exit without waiting for a browser OK |

### `lorebay knowledge decline`

Decline a Knowledge proposal.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the proposal |
| `<PROPOSAL>` | Yes | Proposal UUID |
| `--reason <duplicate|not-needed|not-true|wrong-place>` | No | Reason code for declining the proposal |
| `--duplicate-of <STRING>` | No | Duplicate entry key, ID or path |
| `--text <STRING>` | No | Optional words about the decline |
| `--hash <STRING>` | Yes | Proposal hash you read |

### `lorebay knowledge dismiss`

Dismiss a reversing Knowledge proposal without changing the entry.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the proposal |
| `<PROPOSAL>` | Yes | Proposal ID, or its request's key, address or short link (R-15/K-3 picks one of several) |

### `lorebay knowledge edit`

Change an entry's name, summary or content.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the entry |
| `<ENTRY>` | Yes | Entry path, key, ID, text reference, address or short link |
| `--version <I64>` | Yes | Current version being replaced |
| `--name <STRING>` | No | New display name |
| `--summary <STRING>` | No | New summary of the entry |
| `--content <STRING>` | No | UTF-8 content text |
| `--content-file <PATH|->` | No | Read UTF-8 content from a file, or '-' for standard input |

### `lorebay knowledge erase`

Erase an entry and every version for good, as the space's Owner.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the entry |
| `<ENTRY>` | Yes | Entry path, key, ID, text reference, address or short link |
| `--name <STRING>` | No | Entry's exact name |
| `--yes` | No | Erase without prompting |

### `lorebay knowledge health`

Show Knowledge health counts, waits, and flagged entries ranked by agent reads.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space to inspect |
| `--flag <STRING>` | No | Filter flagged entries by flag code |
| `--folder <STRING>` | No | Filter flagged entries to a folder path |
| `--limit <U64>` | No | Maximum entries to return |
| `--cursor <STRING>` | No | Continue after the cursor from a previous page |
| `--after <STRING>` | No | Continue after the cursor from a previous part |

### `lorebay knowledge history`

List one page of an entry's versions, newest first.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the entry |
| `<ENTRY>` | Yes | Entry path, key, ID, text reference, address or short link |
| `--after <STRING>` | No | Continue after the cursor from a previous part |

### `lorebay knowledge list`

List one page of entries and folders.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space to list entries from |
| `<FOLDER>` | No | Folder path; omit to list the root |
| `--after <STRING>` | No | Continue after the cursor from a previous part |

### `lorebay knowledge move`

Move an entry to another path using its current version.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the entry |
| `<ENTRY>` | Yes | Entry path, key, ID, text reference, address or short link |
| `--to <STRING>` | Yes | New entry path |

### `lorebay knowledge not-me`

Take back an approval or mark an agent recorded in your name.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the entry |
| `<ENTRY>` | Yes | Entry path, key, ID, text reference, address or short link |
| `--version <I64>` | No | Version the approval wrote |
| `--mark <STRING>` | No | Opaque mark selector from the relayed mark |
| `--yes` | No | Take back without a prompt |

### `lorebay knowledge proposals`

List open Knowledge proposals with full review details.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space to list open proposals from |
| `--by <batch|folder>` | No | Group open proposals by batch or folder |
| `--batch <STRING>` | No | Filter to one proposal request by key or ID |
| `--folder <STRING>` | No | Filter to proposals targeting one folder |
| `--after <STRING>` | No | Continue after the cursor from a previous part |

### `lorebay knowledge remove`

Remove an entry directly or open a removal proposal as a Contributor.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the entry |
| `<ENTRY>` | Yes | Entry path, key, ID, text reference, address or short link |
| `--version <I64>` | Yes | Current version being removed |
| `--yes` | No | Confirm removal without prompting |

### `lorebay knowledge restore`

Restore the content and summary of a prior version.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the entry |
| `<ENTRY>` | Yes | Entry path, key, ID, text reference, address or short link |
| `--version <I64>` | Yes | Historical version to restore |

### `lorebay knowledge review-date`

Set or clear an entry's time-sensitive review date.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the entry |
| `<ENTRY>` | Yes | Entry path, key, ID, text reference, address or short link |
| `--on <STRING>` | No | Calendar date as YYYY-MM-DD |
| `--clear` | No | Clear the review date |

### `lorebay knowledge rule`

Mark or unmark a Knowledge entry as a Rule directly, or open a proposal as a Contributor.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the entry |
| `<ENTRY>` | Yes | Entry path, key, ID, text reference, address or short link |
| `--version <I64>` | Yes | Current version being marked |
| `--rule` | No | Whether the entry is a Rule |

### `lorebay knowledge rules`

List the space's Rules and their shares of the Rules limit.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space to list Rules from |
| `--after <STRING>` | No | Continue after the cursor from a previous part |

### `lorebay knowledge show`

Show an entry's latest or chosen version.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the entry |
| `<ENTRY>` | Yes | Entry path, key, ID, text reference, address or short link |
| `--version <I64>` | No | Version number to show |

### `lorebay knowledge up-to-date`

Mark an entry up to date without changing its content.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the entry |
| `<ENTRY>` | Yes | Entry path, key, ID, text reference, address or short link |
| `--version <I64>` | No | Version to mark; defaults to the current version |
| `--quote <STRING>` | No | Your person's exact words when relaying through an agent |

### `lorebay knowledge write`

Write a knowledge entry directly or open a creation proposal as a Contributor.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space to write the entry in |
| `<PATH>` | Yes | Entry path, such as deploy/staging.md |
| `--name <STRING>` | No | Display name override |
| `--summary <STRING>` | Yes | Short summary of the entry |
| `--content <STRING>` | No | UTF-8 content text |
| `--content-file <PATH|->` | No | Read UTF-8 content from a file, or '-' for standard input |

## `lorebay login`

Sign in through a browser on this or another computer.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--server <STRING>` | No | Server host or one of its addresses; defaults to the last one, else asks |
| `--no-browser` | No | Print the sign-in URL instead of opening a browser |
| `--device` | No | Accepted with no effect; sign-in always uses a device code |

## `lorebay logout`

End your sign-in and remove local credentials.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--device <STRING>` | No | Sign out your CLI on another device, by its name |

## `lorebay member`

Manage a space's members.

### `lorebay member add`

Add a person to a space.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space to add the person to |
| `<USERNAME>` | Yes | Username or ID of the person to add |
| `--role <admin|contributor|owner|viewer>` | No | Space role for the person. Defaults to the space's joining role |

### `lorebay member change`

Change a person or sponsored agent's role.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the member |
| `<MEMBER>` | Yes | Username of the person or name or ID of the agent |
| `--sponsor <STRING>` | No | Username or ID of the agent's sponsor |
| `--role <admin|contributor|owner|viewer>` | Yes | New space role for the member |
| `--yes` | No | Confirm making a person a Viewer without prompting |

### `lorebay member list`

List one page of people and their agents.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space to list members from |
| `--after <STRING>` | No | Continue after the cursor from a previous part |

### `lorebay member remove`

Remove a person and their agents after preview and confirmation.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space to remove the person from |
| `<USERNAME>` | Yes | Username of the person to remove |
| `--yes` | No | Confirm removal without prompting |

## `lorebay namespace`

List and show your namespaces.

### `lorebay namespace join-prompt`

Copy the account join prompt and the tool's connect steps.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<NAMESPACE>` | Yes | Namespace slug or ID |
| `--tool <STRING>` | No |  |
| `--prompt-only` | No |  |

### `lorebay namespace list`

List one page of your namespaces, Personal first.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--after <STRING>` | No | Continue after the cursor from a previous part |

### `lorebay namespace show`

Show a namespace's address, your role and what it allows.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<NAMESPACE>` | Yes | Namespace slug or ID |

## `lorebay open`

Print what a short link, an address or a text reference names.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<LINK>` | Yes | Short link, address or text reference, such as lorebay.example.com/t/9kd3mx2q or acme/team#T-1 |
| `--space <STRING>` | No | Space of a #key reference, as a slug or namespace/space |

## `lorebay person`

List an org's people, change a name or role, or remove someone.

### `lorebay person add`

Add a person to the org.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<NAME>` | Yes | The person's name |
| `--id <ID>` | No | The person's ID or username |
| `--username <STRING>` | No | Username for a new account |

### `lorebay person change`

Change a person's name or org role.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<PERSON>` | Yes | Person ID |
| `--name <STRING>` | No | New name |
| `--role <admin|member>` | No | New org role |

### `lorebay person list`

List one page of names and usernames.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--after <STRING>` | No | Continue after the cursor from a previous part |

### `lorebay person remove`

Remove a person from the org after showing what that changes.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<PERSON>` | No | The person's username, display name or ID |
| `--id <UUID>` | No | The person's ID |
| `--yes` | No | Remove without asking |

## `lorebay request`

Read, submit and decide requests.

### `lorebay request answer`

Answer a Question.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the request |
| `<REQUEST>` | Yes | Request key, ID, text reference, address or short link |
| `<ANSWER>` | No | Written answer, including when the Question has options |
| `--option <ID>` | No | ID of the chosen Question option |

### `lorebay request approve`

Approve a Knowledge proposal or an agent's join, by key, ID, address or short link. An Approval is approved only in the browser.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--version <STRING>` | No | Approval version printed by request show for a Knowledge proposal |
| `--hash <STRING>` | No | Proposal hash you read |
| `--path <STRING>` | No | New entry path |
| `--name <STRING>` | No | New display name |
| `--summary <STRING>` | No | New summary of the entry |
| `--content <STRING>` | No | UTF-8 content text |
| `--content-file <PATH|->` | No | Read UTF-8 content from a file, or '-' for standard input |
| `--body-file <PATH|->` | No | Read approval content from a file or standard input |
| `--space <STRING>` | No | Space containing the request |
| `<REQUEST>` | Yes | Request key, ID, text reference, address or short link |
| `--no-wait` | No | Print the destination and exit without waiting for a browser OK |

### `lorebay request change`

Propose changes to an entry's name, summary or content.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the entry |
| `<ENTRY>` | Yes | Entry path, key, ID, text reference, address or short link |
| `--version <I64>` | Yes | Entry version the proposal is based on |
| `--path <STRING>` | No | New entry path |
| `--name <STRING>` | No | New display name |
| `--summary <STRING>` | No | New summary of the entry |
| `--content <STRING>` | No | UTF-8 content text |
| `--content-file <PATH|->` | No | Read UTF-8 content from a file, or '-' for standard input |
| `--rationale <TEXT>` | No | One-line reason for the change (required for agents; not accepted from people) |

### `lorebay request confirm`

Confirm the goal an Achievement request asks about, after reading what it rests on.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the request |
| `<REQUEST>` | Yes | Request key, ID, text reference, address or short link |
| `--yes` | No | Confirm without a prompt |
| `--no-wait` | No | Print the step-up link without waiting |
| `--quote <TEXT>` | No | Exact words of the person you work for (required for agents; not accepted from people) |

### `lorebay request create`

Propose creating a knowledge entry.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space to propose the entry in |
| `<PATH>` | Yes | Entry path, such as deploy/staging.md |
| `--name <STRING>` | No | Display name override |
| `--summary <STRING>` | Yes | Short summary of the entry |
| `--content <STRING>` | No | UTF-8 content text |
| `--content-file <PATH|->` | No | Read UTF-8 content from a file, or '-' for standard input |
| `--rationale <TEXT>` | No | One-line reason for the proposal (required for agents; not accepted from people) |

### `lorebay request decline`

Decline an Approval, single Knowledge proposal, or Question on a finished task by its key, ID, address or short link.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the request |
| `<REQUEST>` | Yes | Request key, ID, text reference, address or short link |
| `--reason <STRING>` | No | Reason for declining the request (optional for Approvals) |
| `--duplicate-of <STRING>` | No | Duplicate entry for a Knowledge decline |
| `--text <STRING>` | No | Optional words for a Knowledge decline |

### `lorebay request delete`

Propose deletion without confirmation; approval deletes the entry.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the entry |
| `<ENTRY>` | Yes | Entry path, key, ID, text reference, address or short link |
| `--version <I64>` | Yes | Entry version the proposal is based on |
| `--rationale <TEXT>` | No | One-line reason for the deletion (required for agents; not accepted from people) |

### `lorebay request list`

List one page of what waits on you, or of one space's requests.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | List this space's requests instead |
| `--status <pending|resolved>` | No | Filter a space's requests by status |
| `--keyword <STRING>` | No | Find a space's requests of any kind by their own words (question, approval, result, checks or proposal; not task/goal titles or join requests) |
| `--after <STRING>` | No | Continue after the cursor from a previous part |

### `lorebay request not-me`

Take back a decision an agent recorded in your name on a request.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the request |
| `<REQUEST>` | Yes | Request key, ID, text reference, address or short link |
| `--decision <ID>` | No | ID of the decision to take back, in place of the one the request offers |
| `--yes` | No | Take back without a prompt |

### `lorebay request not-yet`

Say the goal an Achievement request asks about isn't achieved yet.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the request |
| `<REQUEST>` | Yes | Request key, ID, text reference, address or short link |
| `--reason <STRING>` | Yes | What is still missing |
| `--quote <TEXT>` | No | Exact words of the person you work for (required for agents; not accepted from people) |

### `lorebay request revise`

Revise your own pending request, keeping its key.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the request |
| `<REQUEST>` | Yes | Request key, ID, text reference, address or short link |
| `--proposal-id <STRING>` | Yes | UUID of the proposal to revise |
| `--path <STRING>` | No | New entry path |
| `--name <STRING>` | No | New display name |
| `--summary <STRING>` | No | New summary of the entry |
| `--content <STRING>` | No | UTF-8 content text |
| `--content-file <PATH|->` | No | Read UTF-8 content from a file, or '-' for standard input |
| `--rationale <TEXT>` | No | One-line reason for the revised proposal (agents only; a new value without one drops the earlier reason) |

### `lorebay request revisions`

List one page of a proposal's revisions, newest first, each in full.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the request |
| `<REQUEST>` | Yes | Request key, ID, text reference, address or short link |
| `--proposal-id <STRING>` | Yes | UUID of the proposal |
| `--after <STRING>` | No | Continue after the cursor from a previous part |

### `lorebay request show`

Show a request's fields, content and decision.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the request |
| `<REQUEST>` | Yes | Request key, ID, text reference, address or short link |

### `lorebay request withdraw`

Withdraw your own request and its open proposals.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the request |
| `<REQUEST>` | Yes | Request key, ID, text reference, address or short link |

## `lorebay pin`

List and change a space's pins.

### `lorebay pin add`

Pin a record at the end of the list.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No |  |
| `<RECORD>` | Yes |  |
| `--version <I64>` | No |  |

### `lorebay pin list`

List a space's pins in order.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No |  |
| `--kind <entry|file|goal|link|live-view>` | No |  |
| `--after <STRING>` | No | Continue after the cursor from a previous part |

### `lorebay pin move`

Move a pin to another place.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No |  |
| `<RECORD>` | Yes |  |
| `--to <I64>` | Yes |  |

### `lorebay pin remove`

Unpin a record.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No |  |
| `<RECORD>` | Yes |  |

## `lorebay profile`

Read and change your profile.

### `lorebay profile change`

Change your name, username, time zone or email.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--name <STRING>` | No | New name |
| `--username <STRING>` | No | New username |
| `--time-zone <ZONE>` | No | New IANA time zone |
| `--email <ADDRESS>` | No | New email address |

### `lorebay profile show`

Show your name, username, email and time zone.

Takes no command-specific flags or arguments.

## `lorebay search`

Find spaces, goals, tasks, Knowledge entries and files by name or key.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<WORDS>...` | Yes | Words of a name, or a key such as T-41 |
| `--space <STRING>` | No | Space whose hits come first, as a slug or namespace/space |

## `lorebay server`

Manage the server's accounts.

### `lorebay server setup-link`

Make a setup link that resets a person's sign-in.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<PERSON>` | No | The person's name, username or ID |
| `--id <STRING>` | No | The person's ID |

## `lorebay space`

Manage your spaces.

### `lorebay space archive`

Archive a space and end its agents' work and open requests.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<SPACE>` | Yes | Space to archive |
| `--yes` | No | Confirm the archive without a prompt |

### `lorebay space change`

Change a space's name, About line or settings.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<SPACE>` | Yes | Space slug, such as team |
| `--name <STRING>` | No | New space name |
| `--about <STRING>` | No | New About line, at most 120 characters. An empty string clears the line |
| `--agent-ok` | No | Require a space lead to approve new agents |
| `--agent-role <contributor|viewer>` | No | Default role for joining agents |
| `--visibility <open|private>` | No | Who can find the space in an org |
| `--joining-role <admin|contributor|viewer>` | No | Default role for joining people |
| `--adders <contributors|leads>` | No | Who can add people to the space |

### `lorebay space create`

Create a space you own.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<NAME>` | Yes | Space name, such as "Annual plans" |
| `--slug <STRING>` | No | Slug for the space's address. Defaults to one made from the name |
| `--agent-ok` | No | Require a space lead to approve new agents |
| `--agent-role <contributor|viewer>` | No | Default role for joining agents |
| `--visibility <open|private>` | No | Who can find the space in an org |

### `lorebay space delete`

Permanently delete an archived space.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<SPACE>` | Yes | Space to delete |
| `--name <STRING>` | No | The space's exact name |
| `--yes` | No | Confirm deletion when --name is supplied |

### `lorebay space join`

Join an Open space at its joining role.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<SPACE>` | Yes | Space slug or ID to join, optionally qualified by namespace |

### `lorebay space join-as-owner`

Join a space as an Owner through reach.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<SPACE>` | Yes |  |
| `--yes` | No | Confirm after printing the preview |

### `lorebay space join-prompt`

Read the current prompt for bringing an agent into a space.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<SPACE>` | Yes |  |
| `--tool <STRING>` | No |  |
| `--prompt-only` | No | Print only the text to paste to your agent |

### `lorebay space leave`

Leave a space, passing your goals and open requests on.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<SPACE>` | Yes | Space slug or ID to leave |
| `--goals <GOAL=PERSON>` | Yes | Goal ID or key and the person ID or username to take it |
| `--requests <STRING>` | No | Person ID or username to take your open requests |
| `--yes` | No | Confirm after printing the preview |

### `lorebay space list`

List one page of spaces you can find.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--after <STRING>` | No | Continue after the cursor from a previous part |
| `--view <active|archived>` | No | Which spaces to list Default: `active`. |
| `--visibility <open|private>` | No | Filter by Open or Private visibility |

### `lorebay space restore`

Restore writes and issue a new agent join code.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<SPACE>` | Yes | Space to restore |

### `lorebay space rotate-join-code`

Rotate the space join code; existing members stay in.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<SPACE>` | Yes |  |

### `lorebay space show`

Show a space's fields.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<SPACE>` | Yes | Space slug, such as team |

### `lorebay space use`

Set the space later commands on this device act in.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<SPACE>` | Yes | Space ID, slug or `<namespace>/<space>` |

## `lorebay status`

Show the server and whom the CLI acts as.

Takes no command-specific flags or arguments.

## `lorebay task`

Read and manage a space's tasks.

### `lorebay task accept`

Accept a finished task's result version.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the task |
| `<TASK>` | Yes | Task key, ID, text reference, address or short link |
| `--version <VERSION>` | Yes | Result version you read, such as v1 or 1 |
| `--after <I64>` | Yes | Latest review revision you read (defaults to 0) |

### `lorebay task ask-sponsor`

Ask a quiet task's agent sponsor a question.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the task |
| `<TASK>` | Yes | Task key, ID, text reference, address or short link |
| `--words <STRING>` | Yes | Question for the sponsor |

### `lorebay task cancel`

Cancel a task with a one-line reason.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the task |
| `<TASK-ID>` | Yes | Task key, ID, text reference, address or short link |
| `--reason <STRING>` | Yes | One-line reason for canceling the task |
| `--yes` | No | Confirm cancellation without prompting |

### `lorebay task change`

Change a task's title, result or goal.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the task |
| `<TASK>` | Yes | Task key, ID, text reference, address or short link |
| `--title <STRING>` | No | New task title |
| `--goal <STRING>` | No | Goal key or ID in this space, or `unfiled` |
| `--body-file <PATH|->` | No | Read a JSON object holding result from a file or stdin |

### `lorebay task checkpoint`

Save a checkpoint on a task you hold, as its agent.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--spend-amount <F64>` | No | Your cumulative spend on the goal so far |
| `--spend-unit <STRING>` | No | The reported unit, without conversion |
| `--spend-basis <STRING>` | No |  |
| `--spend-as-of <STRING>` | No | RFC 3339 report time; defaults to now |
| `--space <STRING>` | No | Space containing the task |
| `<TASK>` | Yes | Task key, ID, text reference, address or short link |
| `--headline <STRING>` | Yes | One line on where the work stands |
| `--body <STRING>` | No | The checkpoint's text |
| `--body-file <PATH|->` | No | Read the text from a file or stdin |
| `--steps <DONE/OF>` | No | Such as 3/7 |

### `lorebay task claim`

Claim a planned task or renew your claim, as an agent.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the task |
| `<TASK>` | Yes | Task key, ID, text reference, address or short link |
| `--take-over` | No | Take over another agent's claim where the server allows it |

### `lorebay task create`

Plan a child task under a parent task, as an agent.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the parent task |
| `--parent <STRING>` | Yes | Parent task key, ID, text reference, address or short link |
| `--title <STRING>` | Yes | Planned task title |
| `--brief <STRING>` | No | One line saying what the planned task is for |
| `--blocked-by <STRING>` | Yes | Blocking task key or ID in this space; repeatable |
| `--knowledge <STRING>` | Yes | Linked Knowledge path or ID in this space; repeatable |

### `lorebay task decline`

Decline a finished task's result version.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the task |
| `<TASK>` | Yes | Task key, ID, text reference, address or short link |
| `--version <VERSION>` | Yes | Result version you read, such as v1 or 1 |
| `--reason <duplicate|not-needed|wrong-approach>` | Yes | Reason for declining the task |
| `--of <STRING>` | No | Duplicate task key or ID in the same space |
| `--after <I64>` | Yes | Latest review revision you read (defaults to 0) |

### `lorebay task finish`

Finish a task you hold, with a result headline or failure reason.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<TASK>` | Yes | Task key, ID, text reference, address or short link |
| `--space <STRING>` | No |  |
| `--state <STRING>` | Yes |  |
| `--reason <STRING>` | No |  |
| `--headline <STRING>` | No | One-line result headline |
| `--body-file <PATH|->` | No | JSON file with the remaining finish fields, or - for stdin |
| `--spend-amount <F64>` | No | Your cumulative spend on the goal so far |
| `--spend-unit <STRING>` | No | The reported unit, without conversion |
| `--spend-basis <STRING>` | No |  |
| `--spend-as-of <STRING>` | No | RFC 3339 report time; defaults to now |

### `lorebay task history`

Read one page of a task's checkpoints, oldest first, with the total.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the task |
| `<TASK>` | Yes | Task key, ID, text reference, address or short link |
| `--after <STRING>` | No | Continue after the cursor from a previous part |

### `lorebay task list`

List a space's tasks in their groups, a page of each.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space to list tasks from |
| `--after <STRING>` | No | Continue after the cursor from a previous part |
| `--person <STRING>` | No | Filter by assigned person ID or username |
| `--agent <STRING>` | No | Filter by stable named agent ID |
| `--goal <STRING>` | No | Show only tasks under this goal (key or ID), or unfiled ones with `unfiled` |
| `--state <canceled|done|failed|planned|waiting|working>` | No | Filter by task state |
| `--own` | No | Show only your working and waiting tasks; for a person, their agents' tasks |
| `--claimable` | No | Show only claimable planned tasks |
| `--keyword <STRING>` | No | Search tasks by key, or by keyword in title or result |

### `lorebay task not-me`

Take back a verdict an agent recorded in your name on a task.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the task |
| `<TASK>` | Yes | Task key, ID, text reference, address or short link |
| `--decision <ID>` | Yes | ID of the verdict to take back, as task show prints it |
| `--yes` | No | Take back without a prompt |

### `lorebay task outline`

Read a task's outline as text: its records by chapter, and what waits on people.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the task |
| `<TASK>` | Yes | Task key, ID, text reference, address or short link |
| `--chapter <U64>` | No | Read one chapter, by its number |
| `--part <U64>` | No | Which part of an outline that comes in parts |
| `--revision <STRING>` | No | Revision the text gave; part 2 and later need it |
| `--order <newest|oldest>` | No | Order of chapters and records (default oldest) |

### `lorebay task return`

Return a finished task's result version for another attempt.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the task |
| `<TASK>` | Yes | Task key, ID, text reference, address or short link |
| `--version <VERSION>` | Yes | Result version you read, such as v1 or 1 |
| `--reason <STRING>` | Yes | What needs work before returning the task |
| `--tag <has-errors|incomplete|needs-evidence>` | No | Optional return tag |
| `--after <I64>` | Yes | Latest review revision you read (defaults to 0) |

### `lorebay task review`

Ask for review on a finished task, rotating among outside space leads unless --reviewer is given.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the task |
| `<TASK>` | Yes | Task key, ID, text reference, address or short link |
| `--reviewer <STRING>` | No | Reviewer username or ID (defaults to rotation among outside space leads) |

### `lorebay task show`

Show task fields and the latest result, or list every result version with --results.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the task |
| `<TASK>` | Yes | Task key, ID, text reference, address or short link |
| `--results` | No | List every result version, newest first, each in full |
| `--after <STRING>` | No | Continue after the cursor from a previous part |

### `lorebay task start`

Start a task and hold its claim, as an agent.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the task |
| `--title <STRING>` | Yes | Task title |
| `--goal <STRING>` | No | Goal key or ID in this space; omit for Unfiled |

### `lorebay task verify`

Record a verification pass or failure on one Verified item of a finished task.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <STRING>` | No | Space containing the task |
| `<TASK>` | Yes | Task key, ID, text reference, address or short link |
| `<ITEM>` | Yes | Verified item key, such as V-1 |
| `--pass` | No | Mark the item as passing |
| `--fail` | No | Mark the item as failing |
| `--evidence <STRING>` | No | Link to verification evidence |
| `--note <STRING>` | No | Verification note |
| `--version <I64>` | No | Result version; defaults to the latest version |

## Server executable (`lorebayd`)

Global flags on `lorebayd`:

| Flag | Required | Description |
| --- | --- | --- |
| `--config <PATH>` | No | JSON configuration file. |
| `--dotenv <PATH>` | No | Env file loaded before process environment overrides. |

### `lorebayd hash-password`

Read a password from standard input and print its Argon2id hash.

Takes no command-specific flags or arguments.

### `lorebayd readiness`

Check the configured server's HTTP readiness without starting it.

Takes no command-specific flags or arguments.

### `lorebayd allowlist`

Keep the Sign-up allowlist: add or remove an email address.

#### `lorebayd allowlist add`

Let the address sign up while the sign-up policy is `allowlist`.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<ADDRESS>` | Yes |  |

#### `lorebayd allowlist remove`

Take the address off the list.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<ADDRESS>` | Yes |  |

### `lorebayd restore`

Inspect or hold a restored database.

#### `lorebayd restore hold`

Hold the server at its next start.

Takes no command-specific flags or arguments.

#### `lorebayd restore status`

Report the open hold and the records that need review.

Takes no command-specific flags or arguments.

### `lorebayd rotate-signing-key`

Replace the token-signing key; running servers pick the new one up.

Takes no command-specific flags or arguments.

### `lorebayd serve`

Bind the configured role listeners and run until shutdown.

Takes no command-specific flags or arguments.
