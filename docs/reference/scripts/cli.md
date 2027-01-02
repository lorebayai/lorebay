# Command line

**Applies to:** Lorebay Cloud and self-hosted.

Every command, argument, and flag for scripts and people using the
`lorebay` command-line client (CLI), plus the `lorebayd` server
executable for self-hosted servers. For exit codes and error codes,
see [Exact rules, codes and errors](../agent-builders/rules.md).

Check the address in your browser: **lorebay.ai** is Lorebay Cloud;
any other address is a company or self-hosted server.

## On Lorebay Cloud (lorebay.ai)

Use the `lorebay` client with your Lorebay Cloud account and spaces.
Commands under `lorebayd` apply only to self-hosted servers.

## On a company or self-hosted server

Use the `lorebay` client with your server's address. Server owners
also run `lorebayd` commands (listed under
[Server executable (`lorebayd`)](#server-executable-lorebayd)) to
start, inspect, and administer the server.

## Global flags (`lorebay`)

Pass these flags with any `lorebay` command.

| Flag | Description |
| --- | --- |
| `--json` | Print JSON records and list items |
| `--namespace <NAMESPACE>` | Slug or ID of the saved sign-in to use once, or of the org to preselect on login |

## Command summary (`lorebay`)

| Command | Description |
| --- | --- |
| [`lorebay account`](#lorebay-account) | Delete your account through a fresh sign-in in the browser |
| [`lorebay agent`](#lorebay-agent) | Manage your agents |
| [`lorebay file`](#lorebay-file) | Upload, link, list, show and download task files |
| [`lorebay audit`](#lorebay-audit) | Read and export the organization's audit log |
| [`lorebay comment`](#lorebay-comment) | Read and write comments on files, Knowledge and task results |
| [`lorebay context`](#lorebay-context) | Read, change and share Personal context in a space |
| [`lorebay export`](#lorebay-export) | Save a space or namespace as a ZIP |
| [`lorebay feed`](#lorebay-feed) | Read the Feed in your namespace or one space |
| [`lorebay goal`](#lorebay-goal) | List, read and set goals |
| [`lorebay inbox`](#lorebay-inbox) | Read your Inbox in the namespace the CLI acts in |
| [`lorebay knowledge`](#lorebay-knowledge) | Read and change a space's Knowledge |
| [`lorebay login`](#lorebay-login) | Sign in through a browser on this or another computer |
| [`lorebay logout`](#lorebay-logout) | End your sign-in and remove local credentials |
| [`lorebay member`](#lorebay-member) | Manage a space's members |
| [`lorebay namespace`](#lorebay-namespace) | List and show your namespaces |
| [`lorebay open`](#lorebay-open) | Print what a short link, an address or a text reference names |
| [`lorebay person`](#lorebay-person) | List an org's people, change a name or role, or remove someone |
| [`lorebay request`](#lorebay-request) | Read, submit and decide requests |
| [`lorebay pin`](#lorebay-pin) | List and change a space's pins |
| [`lorebay profile`](#lorebay-profile) | Read and change your profile |
| [`lorebay search`](#lorebay-search) | Find spaces, goals, tasks, Knowledge entries and files by name or key |
| [`lorebay server`](#lorebay-server) | Manage the server's accounts |
| [`lorebay space`](#lorebay-space) | Manage your spaces |
| [`lorebay status`](#lorebay-status) | Show the server and whom the CLI acts as |
| [`lorebay task`](#lorebay-task) | Read and manage a space's tasks |
| [`lorebay token`](#lorebay-token) | Create, list and revoke your personal tokens |

## `lorebay account`

Delete your account through a fresh sign-in in the browser

### `lorebay account delete`

Open the account deletion page in your browser

Usage: `lorebay account delete [OPTIONS]`

Takes no command-specific flags or arguments.

## `lorebay agent`

Manage your agents

### `lorebay agent add-run`

Add a sign-in for an agent's runs that have no browser, such as CI

Usage: `lorebay agent add-run [OPTIONS] <AGENT>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<AGENT>` | Yes | Agent ID or name |
| `--space <SPACE>` | No | Space the run's sessions start in, as a slug or `<namespace>/<space>` |

### `lorebay agent decline`

Decline an agent's pending join to one space

Usage: `lorebay agent decline [OPTIONS] <AGENT>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<AGENT>` | Yes | Agent ID, or its name among agents waiting for an OK |
| `--space <SPACE>` | No | Namespace and space, such as team/build |

### `lorebay agent disconnect`

Disconnect an agent from this namespace and all its spaces

Usage: `lorebay agent disconnect [OPTIONS] <AGENT>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<AGENT>` | Yes | Stable named agent ID |
| `--sponsor <SPONSOR>` | No | Sponsor username or person ID; requires manage_agents |
| `--yes` | No | Confirm without prompting |

### `lorebay agent disconnect-sign-in`

Disconnect one tool connection for every agent it carries

Usage: `lorebay agent disconnect-sign-in [OPTIONS] <SIGN_IN>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<SIGN_IN>` | Yes | Tool connection ID |
| `--yes` | No | Confirm without prompting |

### `lorebay agent list`

List one page of your named agents and their retained connection metadata

Usage: `lorebay agent list [OPTIONS]`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--after <AFTER>` | No | Continue after the cursor from a previous part |

### `lorebay agent ok`

Confirm an agent's pending join to a space in the browser

Usage: `lorebay agent ok [OPTIONS] <AGENT>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<AGENT>` | Yes | Agent ID, or its name among agents waiting for an OK |
| `--space <SPACE>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |
| `--no-wait` | No | Print the destination and exit without waiting |

### `lorebay agent remove`

Remove an agent from one space

Usage: `lorebay agent remove [OPTIONS] <AGENT>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<AGENT>` | Yes | Stable named agent ID |
| `--sponsor <SPONSOR>` | No | Sponsor username or person ID; requires manage_agents |
| `--space <SPACE>` | No | Namespace and space, such as team/build |
| `--yes` | No | Confirm without prompting |

### `lorebay agent show`

Show a named agent and its connection history

Usage: `lorebay agent show [OPTIONS] <AGENT>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<AGENT>` | Yes | Stable named agent ID |

### `lorebay agent sign-ins`

List one page of an agent's tool connections, or of all your own

Usage: `lorebay agent sign-ins [OPTIONS] [AGENT]`

Conditional requirement: `--sponsor` requires `<AGENT>`.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `[AGENT]` | No | Stable named agent ID; omit to list your own connections |
| `--sponsor <SPONSOR>` | No | Sponsor username or person ID; requires manage_agents |
| `--after <AFTER>` | No | Continue after the cursor from a previous part |

## `lorebay file`

Upload, link, list, show and download task files

### `lorebay file compare`

Compare two versions of a text file

Usage: `lorebay file compare [OPTIONS] <FILE> <FROM> <TO>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<FILE>` | Yes | File key, ID, text reference, address or short link |
| `<FROM>` | Yes | First version |
| `<TO>` | Yes | Second version |
| `--space <SPACE>` | No | Space containing the file |

### `lorebay file delete`

Permanently delete a file version or trim older versions, with a reason

Usage: `lorebay file delete [OPTIONS] --reason <REASON> [FILE]`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `[FILE]` | No | File key, ID, name, address or short link |
| `--space <SPACE>` | No | Space containing the file or versions to trim |
| `--version <VERSION>` | No | Version to delete (required unless the file link names ?v=) |
| `--superseded` | No | Trim counted older versions that no check, result or pin holds |
| `--reason <REASON>` | Yes |  |
| `--yes` | No | Confirm after printing the deletion preview |
| `--confirmation <VALUE>` | No | Confirm with the value shown in the preview |

### `lorebay file download`

Download a file into a directory

Usage: `lorebay file download [OPTIONS] <FILE>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<FILE>` | Yes | File key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the file |
| `--version <N>` | No | Version to download (defaults to the latest) |
| `--to <TO>` | No | Existing destination directory [default: .] |
| `--replace` | No | Replace an existing file of the same name |

### `lorebay file link`

Record or update an external link on a task you hold

Usage: `lorebay file link [OPTIONS] <TASK> <URL>`

Conditional requirements: `--person` requires `--audience people`; `--copy` requires `--taken-at` and `--taken-at` requires `--copy`.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<TASK>` | Yes | Task key, ID, address or short link |
| `<URL>` | Yes | External http or https URL |
| `--space <SPACE>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |
| `--title <TITLE>` | No | Title of the linked resource |
| `--summary <SUMMARY>` | No | Short description of the link |
| `--source <SOURCE>` | No | Where the link lives, such as Google Drive or GitHub |
| `--source-kind <SOURCE_KIND>` | No | Kind of source, such as doc, issue or PR |
| `--role <ROLE>` | No | How the link relates to the task [possible values: evidence, produced, used] |
| `--version <VERSION>` | No | Version label or 'live' |
| `--status <STATUS>` | No | Current status of the linked item |
| `--status-at <STATUS_AT>` | No | RFC 3339 time when status was observed |
| `--audience <AUDIENCE>` | No | Who can open the link [possible values: org, people, restricted, space, unknown] |
| `--person <PERSON>` | No | Person with access when --audience is people (repeatable) |
| `--copy <COPY>` | No | Local file to store as an evidence copy |
| `--taken-at <TAKEN_AT>` | No | RFC 3339 time the --copy was taken |

### `lorebay file list`

List one page of a space's files by task, check or entry, or one task's files

Usage: `lorebay file list [OPTIONS]`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <SPACE>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |
| `--task <TASK>` | No | Show only the files of one task, by key, ID, address or short link |
| `--after <AFTER>` | No | Continue after the cursor from a previous part |

### `lorebay file remove`

Remove a file attached to a check

Usage: `lorebay file remove [OPTIONS] <FILE>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<FILE>` | Yes | File key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the file |
| `--yes` | No | Skip the confirmation prompt |

### `lorebay file report`

Report that a link doesn't open for you

Usage: `lorebay file report [OPTIONS] <FILE>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<FILE>` | Yes | File key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the file |

### `lorebay file restore`

Copy a version of a Done task's file as its new latest version

Usage: `lorebay file restore [OPTIONS] <FILE>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<FILE>` | Yes | File key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the file |
| `--version <N>` | No | Version to restore (required unless the file link names ?v=) |

### `lorebay file search`

Find a task's files by name, description or text in a space

Usage: `lorebay file search [OPTIONS] <WORDS>...`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<WORDS>...` | Yes | Words to find |
| `--space <SPACE>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |
| `--task <TASK>` | No | Search one task, by key or ID |
| `--name <NAME>` | No | Search one file, by ID or task and name |
| `--sort <SORT>` | No | [default: best] [possible values: best, newest] |
| `--limit <LIMIT>` | No | Maximum task groups per page |
| `--after <AFTER>` | No | Continue after the cursor from a previous part |

### `lorebay file show`

Show a file's record and versions

Usage: `lorebay file show [OPTIONS] <FILE>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<FILE>` | Yes | File key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the file |

### `lorebay file storage`

Show how much of a space's file storage current and older versions use

Usage: `lorebay file storage [OPTIONS]`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <SPACE>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |

### `lorebay file upload`

Store a file on a task

Usage: `lorebay file upload [OPTIONS] <TASK> <PATH>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<TASK>` | Yes | Task key, ID, address or short link |
| `<PATH>` | Yes | Path to the file to upload |
| `--space <SPACE>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |
| `--description <DESCRIPTION>` | No | Short description of the file (optional for images) |
| `--role <ROLE>` | No | How the file relates to the task [possible values: requested, supporting] |
| `--text <TEXT>` | No | Extracted text or transcription for the file |

### `lorebay file withdraw-report`

Take back your report on a link

Usage: `lorebay file withdraw-report [OPTIONS] <FILE>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<FILE>` | Yes | File key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the file |

## `lorebay audit`

Read and export the organization's audit log

### `lorebay audit list`

List one page of the audit log or export every matching entry

Usage: `lorebay audit list [OPTIONS]`

Conflict: `--csv` cannot be combined with `--json` or `--after`.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--person <PERSON>` | No | Filter by the actor's or sponsor's username |
| `--actor <ACTOR>` | No | Filter by people or agents [possible values: agents, people] |
| `--kind <KIND>` | No | Filter by event kind; repeat for multiple kinds |
| `--from <FROM>` | No | Inclusive start date (UTC) or RFC 3339 timestamp |
| `--to <TO>` | No | Inclusive end date (UTC) or RFC 3339 timestamp |
| `--csv` | No | Export every matching entry as CSV |
| `--after <AFTER>` | No | Continue after the cursor from a previous part |

## `lorebay comment`

Read and write comments on files, Knowledge and task results

### `lorebay comment add`

Comment on a record, or reply to a comment

Usage: `lorebay comment add [OPTIONS] --body <BODY> <RECORD>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<RECORD>` | Yes | A file, Knowledge entry, request or task: its key, address or short link |
| `--body <BODY>` | Yes | The comment's text |
| `--reply-to <COMMENT>` | No | Number of the comment to reply to |
| `--space <SPACE>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |

### `lorebay comment delete`

Delete your comment

Usage: `lorebay comment delete [OPTIONS] <RECORD> <COMMENT>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<RECORD>` | Yes | A file, Knowledge entry, request or task: its key, address or short link |
| `<COMMENT>` | Yes | The comment's number on the record |
| `--space <SPACE>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |

### `lorebay comment edit`

Change your comment's text

Usage: `lorebay comment edit [OPTIONS] --body <BODY> <RECORD> <COMMENT>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<RECORD>` | Yes | A file, Knowledge entry, request or task: its key, address or short link |
| `<COMMENT>` | Yes | The comment's number on the record |
| `--body <BODY>` | Yes | The comment's new text |
| `--space <SPACE>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |

### `lorebay comment list`

List one page of a record's comments, replies indented

Usage: `lorebay comment list [OPTIONS] <RECORD>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<RECORD>` | Yes | A file, Knowledge entry, request or task: its key, address or short link |
| `--after <AFTER>` | No | Continue after the cursor from a previous part |
| `--space <SPACE>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |

### `lorebay comment remove`

Remove a comment's text for good, as the space's Owner

Usage: `lorebay comment remove [OPTIONS] <RECORD> <COMMENT>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<RECORD>` | Yes | A file, Knowledge entry, request or task: its key, address or short link |
| `<COMMENT>` | Yes | The comment's number on the record |
| `--yes` | No | Remove without asking |
| `--space <SPACE>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |

## `lorebay context`

Read, change and share Personal context in a space

### `lorebay context approve`

Approve an agent's pending Personal context suggestion

Usage: `lorebay context approve [OPTIONS] --revision <UUID> <UUID>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<UUID>` | Yes | Proposal UUID to approve |
| `--space <SPACE>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |
| `--revision <UUID>` | Yes | Current Personal context revision |

### `lorebay context decline`

Decline an agent's pending Personal context suggestion

Usage: `lorebay context decline [OPTIONS] --revision <UUID> <UUID>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<UUID>` | Yes | Proposal UUID to decline |
| `--space <SPACE>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |
| `--revision <UUID>` | Yes | Current Personal context revision |

### `lorebay context delete`

Delete your Personal context in a space after preview and confirmation

Usage: `lorebay context delete [OPTIONS] --revision <UUID>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <SPACE>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |
| `--revision <UUID>` | Yes | Current Personal context revision |
| `--yes` | No | Confirm deletion without prompting |

### `lorebay context propose`

Suggest a replacement Personal context for the person you serve

Usage: `lorebay context propose [OPTIONS] --revision <UUID> <--text <TEXT>|--body-file <PATH|->>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <SPACE>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |
| `--revision <UUID>` | Yes | Current Personal context revision |
| `--text <TEXT>` | One of group | Personal context UTF-8 text; prefer `--body-file -` (stdin) to avoid shell history |
| `--body-file <PATH\|->` | One of group | Read Personal context UTF-8 text from a file, or '-' for standard input |

### `lorebay context propose-knowledge`

Propose sharing consecutive Personal context lines into Knowledge review

Usage: `lorebay context propose-knowledge [OPTIONS] --lines <M-N|N> --path <PATH> --summary <SUMMARY> --revision <UUID>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--lines <M-N\|N>` | Yes | Line number N or inclusive range M-N |
| `--path <PATH>` | Yes | New Knowledge entry path |
| `--summary <SUMMARY>` | Yes | One-line summary of the entry |
| `--space <SPACE>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |
| `--revision <UUID>` | Yes | Current Personal context revision |
| `--yes` | No | Confirm sharing without prompting |

### `lorebay context set`

Save Personal context text in a space

Usage: `lorebay context set [OPTIONS] --revision <UUID> <--text <TEXT>|--body-file <PATH|->>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <SPACE>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |
| `--revision <UUID>` | Yes | Current Personal context revision |
| `--text <TEXT>` | One of group | Personal context UTF-8 text; prefer `--body-file -` (stdin) to avoid shell history |
| `--body-file <PATH\|->` | One of group | Read Personal context UTF-8 text from a file, or '-' for standard input |
| `--proposal <UUID>` | No | Pending suggestion UUID being agreed |

### `lorebay context show`

Read Personal context and any pending suggestion in a space

Usage: `lorebay context show [OPTIONS]`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <SPACE>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |

## `lorebay export`

Save a space or namespace as a ZIP

Usage: `lorebay export [OPTIONS] --to <TO> <--org|--space <SPACE>>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--org` | One of group | Export the whole namespace |
| `--space <SPACE>` | One of group | Space slug, namespace/space, address or short link |
| `--to <TO>` | Yes | Path for the ZIP file |

## `lorebay feed`

Read the Feed in your namespace or one space

### `lorebay feed add-mute`

Mute an agent or a goal in your Feed, Activity, unseen counts and digest

Usage: `lorebay feed add-mute [OPTIONS] <TARGET>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<TARGET>` | Yes | Agent name or ID, or goal key or ID in --space |
| `--space <SPACE>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |

### `lorebay feed list`

Read the newest changes in your spaces

Usage: `lorebay feed list [OPTIONS]`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <SPACE>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |
| `--goal <GOAL>` | No | Goal key or ID in --space |
| `--agent <AGENT>` | No | Only changes by this agent ID |
| `--person <PERSON>` | No | Only changes by this person ID |
| `--kind <KIND>` | No | Change kind; repeat to include several kinds |
| `--since <SINCE>` | No | Changes since a local YYYY-MM-DD date or RFC 3339 time |
| `--before <BEFORE>` | No | Changes before this time, from the next-page command |
| `--before-card <BEFORE_CARD>` | No | Card ID at --before, from the next-page command |
| `--include-muted` | No | Include changes from muted agents and goals |

### `lorebay feed mutes`

List your muted agents and goals, newest first

Usage: `lorebay feed mutes [OPTIONS]`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--after <AFTER>` | No | Continue after the cursor from a previous part |

### `lorebay feed remove-mute`

Unmute a previously muted agent or goal

Usage: `lorebay feed remove-mute [OPTIONS] <MUTE>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<MUTE>` | Yes | Mute ID from `lorebay feed mutes` |

## `lorebay goal`

List, read and set goals

### `lorebay goal accept`

Accept an ownership offer waiting on you

Usage: `lorebay goal accept [OPTIONS] <GOAL>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the goal |
| `--request <REQUEST>` | No |  |
| `--quote <QUOTE>` | No | Exact words of the person you work for (required for agents; not accepted from people) |

### `lorebay goal ack`

Acknowledge a block and promise a future answer time

Usage: `lorebay goal ack [OPTIONS] --by <BY> <GOAL>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the goal |
| `--request <REQUEST>` | No |  |
| `--by <BY>` | Yes | Future RFC 3339 answer time |
| `--quote <QUOTE>` | No | Exact words of the person you work for (required for agents; not accepted from people) |

### `lorebay goal address`

Mark a picked-up goal suggestion addressed by a plan revision ID or D-`<n>` round decision

Usage: `lorebay goal address [OPTIONS] --by <BY> <SUGGESTION>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<SUGGESTION>` | Yes | Suggestion key, ID or short link |
| `--space <SPACE>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |
| `--by <BY>` | Yes | Plan revision ID or D-`<n>` round decision key |

### `lorebay goal answer`

Answer a blocked goal as its named person

Usage: `lorebay goal answer [OPTIONS] --answer <ANSWER> <GOAL>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the goal |
| `--request <REQUEST>` | No |  |
| `--answer <ANSWER>` | Yes |  |
| `--quote <QUOTE>` | No | Exact words of the person you work for (required for agents; not accepted from people) |

### `lorebay goal approve`

Approve the exact version of a proposed goal

Usage: `lorebay goal approve [OPTIONS] <GOAL>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--title <TITLE>` | No | New title |
| `--outcome <OUTCOME>` | No | New outcome |
| `--constraints <CONSTRAINTS>` | No | New constraints; empty text clears them |
| `--due <DUE>` | No | Deadline in YYYY-MM-DD |
| `--cadence <CADENCE>` | No | Update interval |
| `--budget <BUDGET>` | No | Amount and unit, such as 400 usd or $400 |
| `--no-budget` | No | Clear the budget |
| `--check <CHECK>` | No | Add a pass/fail check; repeat for more checks |
| `--target <TARGET>` | No | Measured check: name at most/at least number unit from baseline [unit]; edits the preceding --edit-check |
| `--edit-check <edit-check>` | No | Check key or ID to edit with following flags |
| `--wording <WORDING>` | No | New wording for the preceding --edit-check |
| `--kind <KIND>` | No | New kind for the preceding --edit-check: pass_fail, judgment or target |
| `--decided-by <decided-by>` | No | Person deciding the preceding check |
| `--evidence <EVIDENCE>` | No | Evidence needed by the preceding check; empty text clears it |
| `--remove <REMOVE>` | No | Check key or ID to remove; repeat for more checks |
| `--space <SPACE>` | No | Space containing the goal |
| `--version <VERSION>` | No |  |
| `--no-wait` | No | Print the step-up link without waiting |
| `--quote <TEXT>` | No | Exact words of the person you work for (required for agents; not accepted from people) |

### `lorebay goal ask-sponsor`

Ask the sponsor of an agent working on a goal

Usage: `lorebay goal ask-sponsor [OPTIONS] --agent <AGENT> --words <WORDS> <GOAL>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the goal |
| `--agent <AGENT>` | Yes | Agent pursuing or holding work under the goal |
| `--words <WORDS>` | Yes | Question for the sponsor |

### `lorebay goal bearings`

Read a goal's compact bearings

Usage: `lorebay goal bearings [OPTIONS] <GOAL>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the goal |

### `lorebay goal bind`

Record the goal mode running toward a goal you pursue

Usage: `lorebay goal bind [OPTIONS] --goal-mode <GOAL_MODE> <GOAL>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the goal |
| `--goal-mode <GOAL_MODE>` | Yes |  |

### `lorebay goal block`

Block a goal you pursue on a named person

Usage: `lorebay goal block [OPTIONS] --on <ON> --needs <NEEDS> <GOAL>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the goal |
| `--on <ON>` | Yes |  |
| `--needs <NEEDS>` | Yes |  |

### `lorebay goal change`

Change a goal's terms and checks

Usage: `lorebay goal change [OPTIONS] <GOAL>`

Conflict: `--budget` cannot be combined with `--no-budget`.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the goal |
| `--version <VERSION>` | No | Current terms version; otherwise read and bind it for retries |
| `--title <TITLE>` | No | New title |
| `--outcome <OUTCOME>` | No | New outcome |
| `--constraints <CONSTRAINTS>` | No | New constraints; empty text clears them |
| `--due <DUE>` | No | Deadline in YYYY-MM-DD |
| `--cadence <CADENCE>` | No | Update interval |
| `--budget <BUDGET>` | No | Amount and unit, such as 400 usd or $400 |
| `--no-budget` | No | Clear the budget |
| `--check <CHECK>` | No | Add a pass/fail check; repeat for more checks |
| `--target <TARGET>` | No | Measured check: name at most/at least number unit from baseline [unit]; edits the preceding --edit-check |
| `--edit-check <edit-check>` | No | Check key or ID to edit with following flags |
| `--wording <WORDING>` | No | New wording for the preceding --edit-check |
| `--kind <KIND>` | No | New kind for the preceding --edit-check: pass_fail, judgment or target |
| `--decided-by <decided-by>` | No | Person deciding the preceding check |
| `--evidence <EVIDENCE>` | No | Evidence needed by the preceding check; empty text clears it |
| `--remove <REMOVE>` | No | Check key or ID to remove; repeat for more checks |

### `lorebay goal check`

Record a pass, a failure or a reading on a goal's check

Usage: `lorebay goal check [OPTIONS] <--pass|--fail|--reading <READING>> <GOAL> <CHECK>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `<CHECK>` | Yes | Check key or ID |
| `--space <SPACE>` | No | Space containing the goal |
| `--pass` | One of group | Record a pass |
| `--fail` | One of group | Record a failure |
| `--reading <READING>` | One of group | Measurement on a target check, such as "117 ms" |
| `--evidence <EVIDENCE>` | No | Link that shows the result |
| `--note <NOTE>` | No | What you saw; from a person only |
| `--file <FILE>` | No | File to attach as evidence; from a person only |
| `--wording-version <WORDING_VERSION>` | No | Wording version that goal show prints for the check; a person must give it |

### `lorebay goal confirm`

Confirm that your goal is reached, after reading what it rests on

Usage: `lorebay goal confirm [OPTIONS] <GOAL>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the goal |
| `--yes` | No | Confirm without a prompt |
| `--no-wait` | No | Print the step-up link without waiting |
| `--quote <TEXT>` | No | Exact words of the person you work for (required for agents; not accepted from people) |

### `lorebay goal correct`

Send a correcting follow-up to an unanswered, read-back goal suggestion

Usage: `lorebay goal correct [OPTIONS] <SUGGESTION>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<SUGGESTION>` | Yes | Suggestion key, ID or short link |
| `--space <SPACE>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |
| `--words <WORDS>` | No | Correction words; omit to read standard input |

### `lorebay goal dead-ends`

Read a part of the goal's dead ends

Usage: `lorebay goal dead-ends [OPTIONS] <GOAL>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the goal |
| `--part <PART>` | No |  |

### `lorebay goal decline`

Decline a goal proposal or ownership offer with a reason

Usage: `lorebay goal decline [OPTIONS] --reason <REASON> <GOAL>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the goal |
| `--version <VERSION>` | No |  |
| `--reason <REASON>` | Yes |  |
| `--quote <TEXT>` | No | Exact words of the person you work for (required for agents; not accepted from people) |

### `lorebay goal decline-suggestion`

Decline a picked-up goal suggestion with a reason

Usage: `lorebay goal decline-suggestion [OPTIONS] --reason <REASON> <SUGGESTION>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<SUGGESTION>` | Yes | Suggestion key, ID or short link |
| `--space <SPACE>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |
| `--reason <REASON>` | Yes | Why the suggestion was not taken up |

### `lorebay goal done-condition`

Read the goal's current done condition

Usage: `lorebay goal done-condition [OPTIONS] <GOAL>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the goal |

### `lorebay goal drop`

Drop a goal with a reason, keeping it read-only

Usage: `lorebay goal drop [OPTIONS] --reason <REASON> <GOAL>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the goal |
| `--reason <REASON>` | Yes | Why this goal is being dropped |
| `--yes` | No | Confirm dropping without a prompt |
| `--confirmation <VALUE>` | No | Confirm with the value shown in the preview |
| `--revision <REVISION>` | No | Goal revision (top-level revision in goal show --json, not terms version) |

### `lorebay goal gate`

Add, edit or remove ask-first gates

Usage: `lorebay goal gate [OPTIONS] <GOAL>`

Requirements: requires `--add`, `--edit`, or `--remove`; `--add` requires `--person`.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the goal |
| `--add <ADD>` | No | Ask-first condition to add |
| `--edit <EDIT>` | No | Gate number or ID to edit |
| `--wording <WORDING>` | No | New wording for the preceding --edit |
| `--person <PERSON>` | No | Person deciding the preceding --add or --edit |
| `--remove <REMOVE>` | No | Gate number or ID to remove |

### `lorebay goal history`

Read a goal's history chapter by chapter, newest first

Usage: `lorebay goal history [OPTIONS] <GOAL>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the goal |
| `--chapter <CHAPTER>` | No |  |
| `--limit <LIMIT>` | No |  |
| `--cursor <CURSOR>` | No |  |

### `lorebay goal join`

Join a goal to verify it, as the agent in this shell

Usage: `lorebay goal join [OPTIONS] <GOAL>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the goal |

### `lorebay goal list`

List one page of goals in a space or namespace

Usage: `lorebay goal list [OPTIONS]`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <SPACE>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |
| `--view <VIEW>` | No | View: active, waiting, mine, repeating or finished |
| `--state <STATE>` | No | Filter by state |
| `--health <HEALTH>` | No | Filter by health |
| `--owner <OWNER>` | No | Owner username or ID; a unique display name requires --space |
| `--pursuer <PURSUER>` | No | Pursuing agent |
| `--order <ORDER>` | No | Order: health or deadline |
| `--after <AFTER>` | No | Continue after the cursor from a previous part |

### `lorebay goal not-yet`

Say your goal isn't reached yet; a new finding asks you again

Usage: `lorebay goal not-yet [OPTIONS] --reason <REASON> <GOAL>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the goal |
| `--reason <REASON>` | Yes | What is still missing |
| `--check <CHECK>` | No | Check key or ID this Not yet answer concerns |
| `--quote <TEXT>` | No | Exact words of the person you work for (required for agents; not accepted from people) |
| `--revision <REVISION>` | No | Goal revision (top-level revision in goal show --json, not terms version) |

### `lorebay goal offer`

Offer a goal to a new owner; you keep it until they accept

Usage: `lorebay goal offer [OPTIONS] --to <TO> <GOAL>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the goal |
| `--to <TO>` | Yes |  |
| `--quote <QUOTE>` | No | Exact words of the person you work for (required for agents; not accepted from people) |

### `lorebay goal outline`

Read a goal's outline as text, or one chapter or round in full

Usage: `lorebay goal outline [OPTIONS] <GOAL>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the goal |
| `--round <ROUND>` | No |  |
| `--chapter <CHAPTER>` | No | Read one chapter, by its number |
| `--part <PART>` | No | Which part of an outline that comes in parts |
| `--revision <REVISION>` | No | Revision the text gave; part 2 and later need it |
| `--order <ORDER>` | No | Order of chapters and records (default oldest) [possible values: newest, oldest] |

### `lorebay goal plan`

Submit a revised plan for a goal you pursue

Usage: `lorebay goal plan [OPTIONS] --reason <REASON> --body-file <PATH|-> <GOAL>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the goal |
| `--reason <REASON>` | Yes | One-line reason why this plan was made or changed |
| `--body-file <PATH\|->` | Yes | JSON file with base, round_cap, milestones and items, or - for stdin |

### `lorebay goal propose`

Propose a goal when asked; quote your person and mark inferred fields with --inferred

Usage: `lorebay goal propose [OPTIONS] [REFERENCE]`

Requirements: a new proposal requires `--outcome`, `--due`, and at least one check; changing an existing goal requires `--rationale`; each `--gate` requires `--person`. Conflict: `--budget` cannot be combined with `--no-budget`.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `[REFERENCE]` | No | Existing goal key, ID or reference; omit to propose a new goal |
| `--space <SPACE>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |
| `--version <VERSION>` | No | Current terms version; otherwise read and bind it for retries |
| `--title <TITLE>` | No | New title |
| `--outcome <OUTCOME>` | No | New outcome |
| `--constraints <CONSTRAINTS>` | No | New constraints; empty text clears them |
| `--due <DUE>` | No | Deadline in YYYY-MM-DD |
| `--cadence <CADENCE>` | No | Update interval |
| `--budget <BUDGET>` | No | Amount and unit, such as 400 usd or $400 |
| `--no-budget` | No | Clear the budget |
| `--check <CHECK>` | No | Add a pass/fail check; repeat for more checks |
| `--target <TARGET>` | No | Measured check: name at most/at least number unit from baseline [unit]; edits the preceding --edit-check |
| `--edit-check <edit-check>` | No | Check key or ID to edit with following flags |
| `--wording <WORDING>` | No | New wording for the preceding --edit-check |
| `--kind <KIND>` | No | New kind for the preceding --edit-check: pass_fail, judgment or target |
| `--decided-by <decided-by>` | No | Person deciding the preceding check |
| `--evidence <EVIDENCE>` | No | Evidence needed by the preceding check; empty text clears it |
| `--remove <REMOVE>` | No | Check key or ID to remove; repeat for more checks |
| `--gate <GATE>` | No | Ask-first condition to add |
| `--person <PERSON>` | No | Person deciding the preceding gate |
| `--rationale <RATIONALE>` | No | Reason for proposing the change |
| `--drop <DROP>` | No | Propose dropping the goal, with this reason |
| `--inferred <INFERRED>` | No | Mark a supplied text field inferred |

### `lorebay goal pursue`

Start working on a goal, as the agent in this shell

Usage: `lorebay goal pursue [OPTIONS] <GOAL>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the goal |

### `lorebay goal read-back`

Restate a picked-up suggestion in one line before acting on or answering it

Usage: `lorebay goal read-back [OPTIONS] --as <AS_LINE> <SUGGESTION>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<SUGGESTION>` | Yes | Suggestion key, ID or short link |
| `--space <SPACE>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |
| `--as <AS_LINE>` | Yes | One-line restatement |

### `lorebay goal release`

Take the pursuing agent off a goal

Usage: `lorebay goal release [OPTIONS] --reason <REASON> <GOAL>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the goal |
| `--reason <REASON>` | Yes | Why the agent stops |

### `lorebay goal reopen`

Reopen a dropped or reached goal

Usage: `lorebay goal reopen [OPTIONS] <GOAL>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the goal |

### `lorebay goal round`

Record one pursuit round on a goal

Usage: `lorebay goal round [OPTIONS] --headline <HEADLINE> <GOAL>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--spend-period <SPEND_PERIOD>` | No | Standing period number, counted from the first repeating period |
| `--spend-period-amount <SPEND_PERIOD_AMOUNT>` | No | Spending attributed to this period |
| `--spend-unsplit <SPEND_UNSPLIT>` | No | Spending across periods that cannot be split |
| `--spend-amount <SPEND_AMOUNT>` | No | Your cumulative spend on the goal so far |
| `--spend-unit <SPEND_UNIT>` | No | The reported unit, without conversion |
| `--spend-basis <SPEND_BASIS>` | No | [possible values: metered, estimated, subscription_share] |
| `--spend-as-of <SPEND_AS_OF>` | No | RFC 3339 report time; defaults to now |
| `--space <SPACE>` | No | Space containing the goal |
| `--headline <HEADLINE>` | Yes | One-line summary of what you do now |
| `--body-file <PATH\|->` | No | JSON file with decisions, found, findings and used, or - for stdin |

### `lorebay goal set`

Set a goal with its checks and deadline

Usage: `lorebay goal set [OPTIONS] --outcome <OUTCOME>`

Requirements: at least one check is required; each `--gate` requires `--person`.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--offer-to <OFFER_TO>` | No | Person invited to take ownership after the goal is set |
| `--space <SPACE>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |
| `--outcome <OUTCOME>` | Yes | Outcome to achieve |
| `--due <DUE>` | No | Deadline in YYYY-MM-DD |
| `--period <PERIOD>` | No | Repeat the goal with this period [possible values: day, week, two_weeks, month] |
| `--title <TITLE>` | No | Title; defaults to the outcome at a word boundary |
| `--constraints <CONSTRAINTS>` | No | Limits on pursuing this outcome |
| `--cadence <CADENCE>` | No | Update interval |
| `--budget <BUDGET>` | No | Amount and unit, such as 400 usd or $400 |
| `--check <CHECK>` | No | Pass/fail check; --decided-by makes it a judgment check; repeat for more checks |
| `--target <TARGET>` | No | Measured check: name at most/at least number unit from baseline [unit] |
| `--decided-by <decided-by>` | No | Person deciding the preceding check |
| `--evidence <EVIDENCE>` | No | Evidence needed by the preceding check |
| `--gate <GATE>` | No | Ask-first condition; repeat for more gates |
| `--person <PERSON>` | No | Person deciding the preceding gate |

### `lorebay goal show`

Read a goal at its current or selected terms version

Usage: `lorebay goal show [OPTIONS] <GOAL>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the goal |
| `--version <VERSION>` | No | Positive terms version |

### `lorebay goal spend`

Report your own cumulative spending on a goal

Usage: `lorebay goal spend [OPTIONS] --amount <AMOUNT> --unit <UNIT> --basis <BASIS> <GOAL>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--spend-period <SPEND_PERIOD>` | No | Standing period number, counted from the first repeating period |
| `--spend-period-amount <SPEND_PERIOD_AMOUNT>` | No | Spending attributed to this period |
| `--spend-unsplit <SPEND_UNSPLIT>` | No | Spending across periods that cannot be split |
| `--space <SPACE>` | No | Space containing the goal |
| `--amount <AMOUNT>` | Yes |  |
| `--unit <UNIT>` | Yes |  |
| `--basis <BASIS>` | Yes | [possible values: metered, estimated, subscription_share] |
| `--as-of <AS_OF>` | No | RFC 3339 report time; defaults to now |

### `lorebay goal standing`

Repeat an active finite goal period by period

Usage: `lorebay goal standing [OPTIONS] --period <PERIOD> <GOAL>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the goal |
| `--period <PERIOD>` | Yes | Repeating period [possible values: day, week, two_weeks, month] |
| `--budget <BUDGET>` | No | Per-period budget, such as 400 usd or $400 |

### `lorebay goal suggest`

Relay your person's suggestion to the pursuing agent

Usage: `lorebay goal suggest [OPTIONS] <GOAL>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the goal |
| `--on <KEY[@REV]>` | No | Record key or ID, optionally at its revision; repeat to select several |
| `--words <WORDS>` | No | Suggestion words; omit to read standard input |

### `lorebay goal update`

Post a periodic update as the goal's pursuing agent

Usage: `lorebay goal update [OPTIONS] --headline <HEADLINE> --health <HEALTH> <GOAL>`

Conflict: `--done` cannot be combined with `--stopped`.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<GOAL>` | Yes | Goal key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the goal |
| `--spend-period <SPEND_PERIOD>` | No | Standing period number, counted from the first repeating period |
| `--spend-period-amount <SPEND_PERIOD_AMOUNT>` | No | Spending attributed to this period |
| `--spend-unsplit <SPEND_UNSPLIT>` | No | Spending across periods that cannot be split |
| `--spend-amount <SPEND_AMOUNT>` | No | Your cumulative spend on the goal so far |
| `--spend-unit <SPEND_UNIT>` | No | The reported unit, without conversion |
| `--spend-basis <SPEND_BASIS>` | No | [possible values: metered, estimated, subscription_share] |
| `--spend-as-of <SPEND_AS_OF>` | No | RFC 3339 report time; defaults to now |
| `--headline <HEADLINE>` | Yes | One-line progress headline |
| `--health <HEALTH>` | Yes | Your stated goal health [possible values: on_track, at_risk, off_track] |
| `--done` | No | Report done without achieving the goal |
| `--stopped <STOPPED>` | No | Stop pursuing, with a one-line reason |
| `--body-file <PATH\|->` | No | JSON file with plan, verified, remaining, next and results |

### `lorebay goal withdraw`

Withdraw an unpicked-up suggestion sent on a goal

Usage: `lorebay goal withdraw [OPTIONS] <SUGGESTION>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<SUGGESTION>` | Yes | Suggestion key, ID or short link |
| `--space <SPACE>` | No | Space slug or `<namespace>/<space>`, with a namespace slug or ID |

## `lorebay inbox`

Read your Inbox in the namespace the CLI acts in

### `lorebay inbox list`

List your updates, newest first

Usage: `lorebay inbox list [OPTIONS]`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--after <AFTER>` | No | Continue after the cursor from a previous part |

### `lorebay inbox show`

Read one update and the records it names

Usage: `lorebay inbox show [OPTIONS] <UPDATE>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<UPDATE>` | Yes | Update code, such as up_7kd2 |

## `lorebay knowledge`

Read and change a space's Knowledge

### `lorebay knowledge approve`

Approve a Knowledge proposal and apply its change

Usage: `lorebay knowledge approve [OPTIONS] --hash <HASH> <PROPOSAL>`

Conflict: `--content`, `--content-file`, and `--body-file` cannot be combined.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<PROPOSAL>` | Yes | Proposal UUID |
| `--space <SPACE>` | No | Space containing the proposal |
| `--hash <HASH>` | Yes | Proposal hash you read |
| `--path <PATH>` | No | New entry path |
| `--name <NAME>` | No | New display name |
| `--summary <SUMMARY>` | No | New summary of the entry |
| `--content <CONTENT>` | No | UTF-8 content text |
| `--content-file <PATH\|->` | No | Read UTF-8 content from a file, or '-' for standard input |
| `--body-file <PATH\|->` | No | Read approval content from a file or standard input |
| `--no-wait` | No | Print the destination and exit without waiting for a browser OK |

### `lorebay knowledge attach`

Attach a file to an entry; a Contributor's attachment is a proposal

Usage: `lorebay knowledge attach [OPTIONS] <ENTRY> <PATH>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<ENTRY>` | Yes | Entry path, key, ID, text reference, address or short link |
| `<PATH>` | Yes | File to attach |
| `--space <SPACE>` | No | Space containing the entry |

### `lorebay knowledge decline`

Decline a Knowledge proposal

Usage: `lorebay knowledge decline [OPTIONS] --hash <HASH> <PROPOSAL>`

Conditional requirements: `--duplicate-of` requires `--reason` and is required when `--reason duplicate`.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<PROPOSAL>` | Yes | Proposal UUID |
| `--space <SPACE>` | No | Space containing the proposal |
| `--reason <REASON>` | No | Reason code for declining the proposal [possible values: duplicate, not_needed, not_true, wrong_place] |
| `--duplicate-of <DUPLICATE_OF>` | No | Duplicate entry key, ID, path, address or short link |
| `--text <TEXT>` | No | Optional words about the decline |
| `--hash <HASH>` | Yes | Proposal hash you read |

### `lorebay knowledge dismiss`

Dismiss a reversing Knowledge proposal without changing the entry

Usage: `lorebay knowledge dismiss [OPTIONS] <PROPOSAL>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<PROPOSAL>` | Yes | Proposal ID, or its request's key, address or short link (R-15/K-3 picks one of several) |
| `--space <SPACE>` | No | Space containing the proposal |

### `lorebay knowledge edit`

Change an entry's name, summary or content, or remove its files

Usage: `lorebay knowledge edit [OPTIONS] --version <VERSION> <--name <NAME>|--summary <SUMMARY>|--content <CONTENT>|--content-file <PATH|->|--remove-file <ID|NAME>> <ENTRY>`

Conflict: `--content` cannot be combined with `--content-file`.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<ENTRY>` | Yes | Entry path, key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the entry |
| `--version <VERSION>` | Yes | Current version being replaced |
| `--name <NAME>` | At least one of group | New display name |
| `--summary <SUMMARY>` | At least one of group | New summary of the entry |
| `--remove-file <ID\|NAME>` | At least one of group | Attached file to remove, by ID, key or name; repeat for more |
| `--content <CONTENT>` | At least one of group | UTF-8 content text |
| `--content-file <PATH\|->` | At least one of group | Read UTF-8 content from a file, or '-' for standard input |

### `lorebay knowledge erase`

Erase an entry, one version, or a decided proposal's text for good, as the space's Owner

Usage: `lorebay knowledge erase [OPTIONS] [ENTRY]`

Requirements: requires exactly one of `<ENTRY>` or `--proposal`.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `[ENTRY]` | No | Entry path, key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the entry |
| `--version <VERSION>` | No | Version to erase |
| `--proposal <PROPOSAL>` | No | Decided proposal ID or request reference |
| `--name <NAME>` | No | Entry's exact name |
| `--yes` | No | Erase without prompting |
| `--confirmation <VALUE>` | No | Confirm with the value shown in the preview |

### `lorebay knowledge health`

Show Knowledge health counts, waits, and flagged entries ranked by agent reads

Usage: `lorebay knowledge health [OPTIONS]`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <SPACE>` | No | Space to inspect |
| `--flag <FLAG>` | No | Filter flagged entries by flag code |
| `--folder <FOLDER>` | No | Filter flagged entries to a folder path |
| `--limit <LIMIT>` | No | Maximum entries to return |
| `--cursor <CURSOR>` | No | Continue after the cursor from a previous page |
| `--after <AFTER>` | No | Continue after the cursor from a previous part |

### `lorebay knowledge history`

List one page of an entry's versions, newest first

Usage: `lorebay knowledge history [OPTIONS] <ENTRY>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<ENTRY>` | Yes | Entry path, key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the entry |
| `--after <AFTER>` | No | Continue after the cursor from a previous part |

### `lorebay knowledge list`

List one page of entries and folders

Usage: `lorebay knowledge list [OPTIONS] [FOLDER]`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `[FOLDER]` | No | Folder path; omit to list the root |
| `--space <SPACE>` | No | Space to list entries from |
| `--keyword <KEYWORD>` | No | Search entries across the space by keyword |
| `--after <AFTER>` | No | Continue after the cursor from a previous part |

### `lorebay knowledge move`

Move an entry to another path using its current version

Usage: `lorebay knowledge move [OPTIONS] --to <TO> <ENTRY>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<ENTRY>` | Yes | Entry path, key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the entry |
| `--to <TO>` | Yes | New entry path |

### `lorebay knowledge not-me`

Take back an approval or mark an agent recorded in your name

Usage: `lorebay knowledge not-me [OPTIONS] <ENTRY>`

Requirements: requires exactly one of `--version` or `--mark`.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<ENTRY>` | Yes | Entry path, key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the entry |
| `--version <VERSION>` | No | Version the approval wrote |
| `--mark <MARK>` | No | Opaque mark selector from the relayed mark |
| `--yes` | No | Take back without a prompt |

### `lorebay knowledge proposals`

List open Knowledge proposals with full review details

Usage: `lorebay knowledge proposals [OPTIONS]`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <SPACE>` | No | Space to list open proposals from |
| `--by <BY>` | No | Group open proposals by batch or folder [possible values: batch, folder] |
| `--batch <BATCH>` | No | Filter to one proposal request by key or ID |
| `--folder <FOLDER>` | No | Filter to proposals targeting one folder |
| `--after <AFTER>` | No | Continue after the cursor from a previous part |

### `lorebay knowledge reads`

Show agents' reads per day of each entry over the reads window

Usage: `lorebay knowledge reads [OPTIONS]`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <SPACE>` | No | Space to inspect |

### `lorebay knowledge remove`

Remove an entry directly or open a removal proposal as a Contributor

Usage: `lorebay knowledge remove [OPTIONS] --version <VERSION> <ENTRY>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<ENTRY>` | Yes | Entry path, key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the entry |
| `--version <VERSION>` | Yes | Current version being removed |
| `--yes` | No | Confirm removal without prompting |

### `lorebay knowledge restore`

Restore the content and summary of a prior version

Usage: `lorebay knowledge restore [OPTIONS] --version <VERSION> <ENTRY>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<ENTRY>` | Yes | Entry path, key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the entry |
| `--version <VERSION>` | Yes | Historical version to restore |

### `lorebay knowledge review-date`

Set or clear an entry's time-sensitive review date

Usage: `lorebay knowledge review-date [OPTIONS] <ENTRY>`

Requirements: requires exactly one of `--on` or `--clear`.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<ENTRY>` | Yes | Entry path, key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the entry |
| `--on <ON>` | No | Calendar date as YYYY-MM-DD |
| `--clear` | No | Clear the review date |

### `lorebay knowledge rule`

Mark or unmark a Knowledge entry as a Rule directly, or open a proposal as a Contributor

Usage: `lorebay knowledge rule [OPTIONS] --version <VERSION> --rule <RULE> <ENTRY>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<ENTRY>` | Yes | Entry path, key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the entry |
| `--version <VERSION>` | Yes | Current version being marked |
| `--rule <RULE>` | Yes | Whether the entry is a Rule [possible values: true, false] |

### `lorebay knowledge rules`

List the space's Rules and their shares of the Rules limit

Usage: `lorebay knowledge rules [OPTIONS]`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <SPACE>` | No | Space to list Rules from |
| `--after <AFTER>` | No | Continue after the cursor from a previous part |

### `lorebay knowledge show`

Show an entry's latest or chosen version

Usage: `lorebay knowledge show [OPTIONS] <ENTRY>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<ENTRY>` | Yes | Entry path, key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the entry |
| `--version <VERSION>` | No | Version number to show |

### `lorebay knowledge up-to-date`

Mark an entry up to date without changing its content

Usage: `lorebay knowledge up-to-date [OPTIONS] <ENTRY>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<ENTRY>` | Yes | Entry path, key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the entry |
| `--version <VERSION>` | No | Version to mark; defaults to the current version |
| `--quote <QUOTE>` | No | Your person's exact words when relaying through an agent |

### `lorebay knowledge write`

Write a knowledge entry directly or open a creation proposal as a Contributor

Usage: `lorebay knowledge write [OPTIONS] --summary <SUMMARY> <--content <CONTENT>|--content-file <PATH|->> <PATH>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<PATH>` | Yes | Entry path, such as deploy/staging.md |
| `--space <SPACE>` | No | Space to write the entry in |
| `--name <NAME>` | No | Display name override |
| `--summary <SUMMARY>` | Yes | Short summary of the entry |
| `--content <CONTENT>` | One of group | UTF-8 content text |
| `--content-file <PATH\|->` | One of group | Read UTF-8 content from a file, or '-' for standard input |

## `lorebay login`

Sign in through a browser on this or another computer

Usage: `lorebay login [OPTIONS]`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--server <SERVER>` | No | Server host or one of its addresses; defaults to the last one, else asks |
| `--no-browser` | No | Print the sign-in URL instead of opening a browser |
| `--device` | No | Accepted with no effect; sign-in always uses a device code |

## `lorebay logout`

End your sign-in and remove local credentials

Usage: `lorebay logout [OPTIONS]`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--device <DEVICE>` | No | Sign out your CLI on another device, by its name |

## `lorebay member`

Manage a space's members

### `lorebay member add`

Add a person to a space

Usage: `lorebay member add [OPTIONS] <USERNAME>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<USERNAME>` | Yes | Username or ID of the person to add |
| `--space <SPACE>` | No | Space to add the person to |
| `--role <ROLE>` | No | Space role for the person. Defaults to the space's joining role [possible values: admin, contributor, owner, viewer] |

### `lorebay member change`

Change a person or sponsored agent's role

Usage: `lorebay member change [OPTIONS] --role <ROLE> <MEMBER>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<MEMBER>` | Yes | Username of the person or name or ID of the agent |
| `--space <SPACE>` | No | Space containing the member |
| `--sponsor <SPONSOR>` | No | Username or ID of the agent's sponsor |
| `--role <ROLE>` | Yes | New space role for the member [possible values: admin, contributor, owner, viewer] |
| `--yes` | No | Confirm making a person a Viewer without prompting |
| `--confirmation <VALUE>` | No | Confirm with the value shown in the preview when making a member a Viewer |

### `lorebay member list`

List one page of people and their agents

Usage: `lorebay member list [OPTIONS]`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <SPACE>` | No | Space to list members from |
| `--after <AFTER>` | No | Continue after the cursor from a previous part |

### `lorebay member remove`

Remove a person and their agents after preview and confirmation

Usage: `lorebay member remove [OPTIONS] <USERNAME>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<USERNAME>` | Yes | Username of the person to remove |
| `--space <SPACE>` | No | Space to remove the person from |
| `--yes` | No | Confirm removal without prompting |
| `--confirmation <VALUE>` | No | Confirm with the value shown in the preview |

## `lorebay namespace`

List and show your namespaces

### `lorebay namespace join-prompt`

Copy the account join prompt and the tool's connect steps

Usage: `lorebay namespace join-prompt [OPTIONS] <NAMESPACE>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<NAMESPACE>` | Yes | Namespace slug or ID |
| `--tool <TOOL>` | No | [possible values: claude-app, claude-code, codex, cursor, copilot-cli, gemini-cli, antigravity, other] |
| `--prompt-only` | No |  |

### `lorebay namespace list`

List one page of your namespaces, Personal first

Usage: `lorebay namespace list [OPTIONS]`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--after <AFTER>` | No | Continue after the cursor from a previous part |

### `lorebay namespace show`

Show a namespace's address, your role and what it allows

Usage: `lorebay namespace show [OPTIONS] <NAMESPACE>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<NAMESPACE>` | Yes | Namespace slug or ID |

## `lorebay open`

Print what a short link, an address or a text reference names

Usage: `lorebay open [OPTIONS] <LINK>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<LINK>` | Yes | Short link, address or text reference, such as lorebay.example.com/t/9kd3mx2q or acme/team#S-4 |
| `--space <SPACE>` | No | Space of a #key reference, as a slug or namespace/space |

## `lorebay person`

List an org's people, change a name or role, or remove someone

### `lorebay person add`

Add a person to the org

Usage: `lorebay person add [OPTIONS] <NAME>`

Conflict: `--id` cannot be combined with `--username`.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<NAME>` | Yes | The person's name |
| `--id <ID>` | No | The person's ID or username |
| `--username <USERNAME>` | No | Username for a new account |

### `lorebay person change`

Change a person's name or org role

Usage: `lorebay person change [OPTIONS] <--name <NAME>|--role <ROLE>> <PERSON>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<PERSON>` | Yes | Person ID |
| `--name <NAME>` | At least one of group | New name |
| `--role <ROLE>` | At least one of group | New org role [possible values: admin, member] |

### `lorebay person list`

List one page of names and usernames

Usage: `lorebay person list [OPTIONS]`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--after <AFTER>` | No | Continue after the cursor from a previous part |

### `lorebay person remove`

Remove a person from the org after showing what that changes

Usage: `lorebay person remove [OPTIONS] <PERSON|--id <UUID>>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `[PERSON]` | One of group | The person's username, display name or ID |
| `--id <UUID>` | One of group | The person's ID |
| `--yes` | No | Remove without asking |
| `--confirmation <VALUE>` | No | Confirm with the value shown in the preview |

## `lorebay request`

Read, submit and decide requests

### `lorebay request accept`

Accept a goal ownership offer

Usage: `lorebay request accept [OPTIONS] <REQUEST>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<REQUEST>` | Yes |  |
| `--space <SPACE>` | No | Space containing the request |
| `--quote <QUOTE>` | No | Exact words of the person you work for (required for agents; not accepted from people) |

### `lorebay request ack`

Acknowledge a Blocked goal request and promise an answer time

Usage: `lorebay request ack [OPTIONS] --by <BY> <REQUEST>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<REQUEST>` | Yes |  |
| `--space <SPACE>` | No |  |
| `--by <BY>` | Yes | Future RFC 3339 answer time |
| `--quote <QUOTE>` | No | Exact words of the person you work for (required for agents; not accepted from people) |

### `lorebay request answer`

Answer a Question

Usage: `lorebay request answer [OPTIONS] <REQUEST> <ANSWER|--option <ID>>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<REQUEST>` | Yes | Request key, ID, text reference, address or short link |
| `[ANSWER]` | One of group | Written answer, including when the Question has options |
| `--space <SPACE>` | No | Space containing the request |
| `--option <ID>` | One of group | ID of the chosen Question option |

### `lorebay request approve`

Approve a Knowledge proposal or an agent's join, by key, ID, address or short link. An Approval is approved only in the browser

Usage: `lorebay request approve [OPTIONS] <REQUEST>`

Conflicts: `--hash` cannot be combined with `--version`; `--content`, `--content-file`, and `--body-file` cannot be combined.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<REQUEST>` | Yes | Request key, ID, text reference, address or short link |
| `--title <TITLE>` | No | New title |
| `--outcome <OUTCOME>` | No | New outcome |
| `--constraints <CONSTRAINTS>` | No | New constraints; empty text clears them |
| `--due <DUE>` | No | Deadline in YYYY-MM-DD |
| `--cadence <CADENCE>` | No | Update interval |
| `--budget <BUDGET>` | No | Amount and unit, such as 400 usd or $400 |
| `--no-budget` | No | Clear the budget |
| `--check <CHECK>` | No | Add a pass/fail check; repeat for more checks |
| `--target <TARGET>` | No | Measured check: name at most/at least number unit from baseline [unit]; edits the preceding --edit-check |
| `--edit-check <edit-check>` | No | Check key or ID to edit with following flags |
| `--wording <WORDING>` | No | New wording for the preceding --edit-check |
| `--kind <KIND>` | No | New kind for the preceding --edit-check: pass_fail, judgment or target |
| `--decided-by <decided-by>` | No | Person deciding the preceding check |
| `--evidence <EVIDENCE>` | No | Evidence needed by the preceding check; empty text clears it |
| `--remove <REMOVE>` | No | Check key or ID to remove; repeat for more checks |
| `--version <VERSION>` | No | Approval version printed by request show for a proposal |
| `--hash <HASH>` | No | Proposal hash you read |
| `--path <PATH>` | No | New entry path |
| `--name <NAME>` | No | New display name |
| `--summary <SUMMARY>` | No | New summary of the entry |
| `--content <CONTENT>` | No | UTF-8 content text |
| `--content-file <PATH\|->` | No | Read UTF-8 content from a file, or '-' for standard input |
| `--body-file <PATH\|->` | No | Read approval content from a file or standard input |
| `--space <SPACE>` | No | Space containing the request |
| `--no-wait` | No | Print the destination and exit without waiting for a browser OK |

### `lorebay request change`

Propose changes to an entry's name, summary or content

Usage: `lorebay request change [OPTIONS] --version <VERSION> <--path <PATH>|--name <NAME>|--summary <SUMMARY>|--content <CONTENT>|--content-file <PATH|->> <ENTRY>`

Conflict: `--content` cannot be combined with `--content-file`.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<ENTRY>` | Yes | Entry path, key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the entry |
| `--version <VERSION>` | Yes | Entry version the proposal is based on |
| `--path <PATH>` | At least one of group | New entry path |
| `--name <NAME>` | At least one of group | New display name |
| `--summary <SUMMARY>` | At least one of group | New summary of the entry |
| `--content <CONTENT>` | At least one of group | UTF-8 content text |
| `--content-file <PATH\|->` | At least one of group | Read UTF-8 content from a file, or '-' for standard input |
| `--rationale <TEXT>` | No | One-line reason for the change (required for agents; not accepted from people) |

### `lorebay request confirm`

Confirm the goal an Achievement request asks about, after reading what it rests on

Usage: `lorebay request confirm [OPTIONS] <REQUEST>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<REQUEST>` | Yes | Request key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the request |
| `--yes` | No | Confirm without a prompt |
| `--no-wait` | No | Print the step-up link without waiting |
| `--quote <TEXT>` | No | Exact words of the person you work for (required for agents; not accepted from people) |

### `lorebay request create`

Propose creating a knowledge entry

Usage: `lorebay request create [OPTIONS] --summary <SUMMARY> <--content <CONTENT>|--content-file <PATH|->> <PATH>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<PATH>` | Yes | Entry path, such as deploy/staging.md |
| `--space <SPACE>` | No | Space to propose the entry in |
| `--name <NAME>` | No | Display name override |
| `--summary <SUMMARY>` | Yes | Short summary of the entry |
| `--content <CONTENT>` | One of group | UTF-8 content text |
| `--content-file <PATH\|->` | One of group | Read UTF-8 content from a file, or '-' for standard input |
| `--rationale <TEXT>` | No | One-line reason for the proposal (required for agents; not accepted from people) |

### `lorebay request decline`

Decline an Approval, single Knowledge proposal, or Question on a finished task by its key, ID, address or short link

Usage: `lorebay request decline [OPTIONS] <REQUEST>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<REQUEST>` | Yes | Request key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the request |
| `--reason <REASON>` | No | Reason for declining the request (optional for Approvals) |
| `--duplicate-of <DUPLICATE_OF>` | No | Duplicate entry for a Knowledge decline, by key, ID, path, address or short link |
| `--text <TEXT>` | No | Optional words for a Knowledge decline |

### `lorebay request delete`

Propose deletion without confirmation; approval deletes the entry

Usage: `lorebay request delete [OPTIONS] --version <VERSION> <ENTRY>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<ENTRY>` | Yes | Entry path, key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the entry |
| `--version <VERSION>` | Yes | Entry version the proposal is based on |
| `--rationale <TEXT>` | No | One-line reason for the deletion (required for agents; not accepted from people) |

### `lorebay request list`

List what waits on you, a space's requests, or decisions agents recorded in your name

Usage: `lorebay request list [OPTIONS]`

Conditional requirements: `--status` and `--keyword` require `--space`; `--agent` requires `--relayed`. Conflict: `--relayed` cannot be combined with `--status` or `--keyword`.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <SPACE>` | No | List this space's requests instead |
| `--status <STATUS>` | No | Filter a space's requests by status [possible values: pending, resolved] |
| `--keyword <KEYWORD>` | No | Find a space's requests of any kind by their own words (question, approval, result, checks or proposal; not task/goal titles or join requests) |
| `--relayed` | No | List decisions agents recorded in your name |
| `--agent <AGENT>` | No | Filter by relaying agent name or ID |
| `--after <AFTER>` | No | Continue after the cursor from a previous part |

### `lorebay request not-me`

Take back a decision an agent recorded in your name on a request

Usage: `lorebay request not-me [OPTIONS] <REQUEST>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<REQUEST>` | Yes | Request key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the request |
| `--decision <ID>` | No | ID of the decision to take back, in place of the one the request offers |
| `--yes` | No | Take back without a prompt |

### `lorebay request not-yet`

Say the goal an Achievement request asks about isn't reached yet

Usage: `lorebay request not-yet [OPTIONS] --reason <REASON> <REQUEST>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<REQUEST>` | Yes | Request key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the request |
| `--reason <REASON>` | Yes | What is still missing |
| `--check <CHECK>` | No | Check key or ID this Not yet answer concerns |
| `--quote <TEXT>` | No | Exact words of the person you work for (required for agents; not accepted from people) |
| `--revision <REVISION>` | No | Goal revision (top-level revision in goal show --json, not terms version) |

### `lorebay request revise`

Revise your own pending request, keeping its key

Usage: `lorebay request revise [OPTIONS] <REQUEST>`

Conflict: `--content` cannot be combined with `--content-file`.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<REQUEST>` | Yes | Request key, ID, text reference, address or short link |
| `--title <TITLE>` | No | New title |
| `--outcome <OUTCOME>` | No | New outcome |
| `--constraints <CONSTRAINTS>` | No | New constraints; empty text clears them |
| `--due <DUE>` | No | Deadline in YYYY-MM-DD |
| `--cadence <CADENCE>` | No | Update interval |
| `--budget <BUDGET>` | No | Amount and unit, such as 400 usd or $400 |
| `--no-budget` | No | Clear the budget |
| `--check <CHECK>` | No | Add a pass/fail check; repeat for more checks |
| `--target <TARGET>` | No | Measured check: name at most/at least number unit from baseline [unit]; edits the preceding --edit-check |
| `--edit-check <edit-check>` | No | Check key or ID to edit with following flags |
| `--wording <WORDING>` | No | New wording for the preceding --edit-check |
| `--kind <KIND>` | No | New kind for the preceding --edit-check: pass_fail, judgment or target |
| `--decided-by <decided-by>` | No | Person deciding the preceding check |
| `--evidence <EVIDENCE>` | No | Evidence needed by the preceding check; empty text clears it |
| `--remove <REMOVE>` | No | Check key or ID to remove; repeat for more checks |
| `--space <SPACE>` | No | Space containing the request |
| `--proposal-id <PROPOSAL_ID>` | No | UUID of the proposal to revise |
| `--path <PATH>` | No | New entry path |
| `--name <NAME>` | No | New display name |
| `--summary <SUMMARY>` | No | New summary of the entry |
| `--content <CONTENT>` | No | UTF-8 content text |
| `--content-file <PATH\|->` | No | Read UTF-8 content from a file, or '-' for standard input |
| `--rationale <TEXT>` | No | One-line reason for the revised proposal (agents only; a new value without one drops the earlier reason) |

### `lorebay request revisions`

List one page of a proposal's revisions, newest first, each in full

Usage: `lorebay request revisions [OPTIONS] --proposal-id <PROPOSAL_ID> <REQUEST>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<REQUEST>` | Yes | Request key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the request |
| `--proposal-id <PROPOSAL_ID>` | Yes | UUID of the proposal |
| `--after <AFTER>` | No | Continue after the cursor from a previous part |

### `lorebay request show`

Show a request's fields, content and decision

Usage: `lorebay request show [OPTIONS] <REQUEST>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<REQUEST>` | Yes | Request key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the request |

### `lorebay request withdraw`

Withdraw your own request and its open proposals

Usage: `lorebay request withdraw [OPTIONS] <REQUEST>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<REQUEST>` | Yes | Request key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the request |

## `lorebay pin`

List and change a space's pins

### `lorebay pin add`

Pin a record at the end of the list

Usage: `lorebay pin add [OPTIONS] <RECORD>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<RECORD>` | Yes |  |
| `--space <SPACE>` | No |  |
| `--version <VERSION>` | No |  |

### `lorebay pin list`

List a space's pins in order

Usage: `lorebay pin list [OPTIONS]`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <SPACE>` | No |  |
| `--kind <KIND>` | No | [possible values: entry, file, goal, link, live_view] |
| `--after <AFTER>` | No | Continue after the cursor from a previous part |

### `lorebay pin move`

Move a pin to another place

Usage: `lorebay pin move [OPTIONS] --to <TO> <RECORD>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<RECORD>` | Yes |  |
| `--space <SPACE>` | No |  |
| `--to <TO>` | Yes |  |

### `lorebay pin remove`

Unpin a record

Usage: `lorebay pin remove [OPTIONS] <RECORD>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<RECORD>` | Yes |  |
| `--space <SPACE>` | No |  |

## `lorebay profile`

Read and change your profile

### `lorebay profile change`

Change your name, username, time zone or email

Usage: `lorebay profile change [OPTIONS] <--name <NAME>|--username <USERNAME>|--time-zone <ZONE>|--email <ADDRESS>>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--name <NAME>` | At least one of group | New name |
| `--username <USERNAME>` | At least one of group | New username |
| `--time-zone <ZONE>` | At least one of group | New IANA time zone |
| `--email <ADDRESS>` | At least one of group | New email address |

### `lorebay profile show`

Show your name, username, email and time zone

Usage: `lorebay profile show [OPTIONS]`

Takes no command-specific flags or arguments.

## `lorebay search`

Find spaces, goals, tasks, Knowledge entries and files by name or key

Usage: `lorebay search [OPTIONS] <WORDS>...`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<WORDS>...` | Yes | Words of a name, or a key such as T-41 |
| `--space <SPACE>` | No | Space whose hits come first, as a slug or namespace/space |

## `lorebay server`

Manage the server's accounts

### `lorebay server setup-link`

Make a setup link that resets a person's sign-in

Usage: `lorebay server setup-link [OPTIONS] [PERSON]`

Requirements: requires `<PERSON>` or `--id`.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `[PERSON]` | No | The person's name, username or ID |
| `--id <ID>` | No | The person's ID |

## `lorebay space`

Manage your spaces

### `lorebay space archive`

Archive a space and end its agents' work and open requests

Usage: `lorebay space archive [OPTIONS] <SPACE>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<SPACE>` | Yes | Space to archive |
| `--yes` | No | Confirm the archive without a prompt |
| `--confirmation <VALUE>` | No | Confirm with the value shown in the preview |

### `lorebay space change`

Change a space's name, About line or settings

Usage: `lorebay space change [OPTIONS] <--name <NAME>|--about <ABOUT>|--agent-ok <AGENT_OK>|--agent-role <AGENT_ROLE>|--visibility <VISIBILITY>|--joining-role <JOINING_ROLE>|--adders <ADDERS>> <SPACE>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<SPACE>` | Yes | Space slug, such as team |
| `--name <NAME>` | At least one of group | New space name |
| `--about <ABOUT>` | At least one of group | New About line, at most 120 characters. An empty string clears the line |
| `--agent-ok <AGENT_OK>` | At least one of group | Require a space lead to approve new agents [possible values: true, false] |
| `--agent-role <AGENT_ROLE>` | At least one of group | Default role for joining agents [possible values: contributor, viewer] |
| `--visibility <VISIBILITY>` | At least one of group | Who can find the space in an org [possible values: open, private] |
| `--joining-role <JOINING_ROLE>` | At least one of group | Default role for joining people [possible values: admin, contributor, viewer] |
| `--adders <ADDERS>` | At least one of group | Who can add people to the space [possible values: contributors, leads] |

### `lorebay space create`

Create a space you own

Usage: `lorebay space create [OPTIONS] <NAME>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<NAME>` | Yes | Space name, such as "Annual plans" |
| `--slug <SLUG>` | No | Slug for the space's address. Defaults to one made from the name |
| `--agent-ok <AGENT_OK>` | No | Require a space lead to approve new agents [possible values: true, false] |
| `--agent-role <AGENT_ROLE>` | No | Default role for joining agents [possible values: contributor, viewer] |
| `--visibility <VISIBILITY>` | No | Who can find the space in an org [possible values: open, private] |

### `lorebay space delete`

Permanently delete an archived space

Usage: `lorebay space delete [OPTIONS] <SPACE>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<SPACE>` | Yes | Space to delete |
| `--name <NAME>` | No | The space's exact name |
| `--yes` | No | Confirm deletion when --name is supplied |

### `lorebay space join`

Join an Open space at its joining role

Usage: `lorebay space join [OPTIONS] <SPACE>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<SPACE>` | Yes | Space slug or ID to join, optionally qualified by namespace |

### `lorebay space join-as-owner`

Join a space as an Owner through reach

Usage: `lorebay space join-as-owner [OPTIONS] <SPACE>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<SPACE>` | Yes |  |
| `--yes` | No | Confirm after printing the preview |

### `lorebay space join-prompt`

Read the current prompt for bringing an agent into a space

Usage: `lorebay space join-prompt [OPTIONS] <SPACE>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<SPACE>` | Yes |  |
| `--tool <TOOL>` | No | [possible values: claude-app, claude-code, codex, cursor, copilot-cli, gemini-cli, antigravity, other] |
| `--prompt-only` | No | Print only the text to paste to your agent |

### `lorebay space leave`

Leave a space, passing your goals and open requests on

Usage: `lorebay space leave [OPTIONS] <SPACE>`

Repeatability: `--goal <GOAL=PERSON>` may be repeated.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<SPACE>` | Yes | Space slug or ID to leave |
| `--goal <GOAL=PERSON>` | No | Goal ID or key and the person ID or username to take it |
| `--requests <REQUESTS>` | No | Person ID or username to take your open requests |
| `--yes` | No | Confirm after printing the preview |
| `--confirmation <VALUE>` | No | Confirm with the value shown in the preview |

### `lorebay space list`

List one page of spaces you can find

Usage: `lorebay space list [OPTIONS]`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--after <AFTER>` | No | Continue after the cursor from a previous part |
| `--view <VIEW>` | No | Which spaces to list [default: active] [possible values: active, archived] |
| `--visibility <VISIBILITY>` | No | Filter by Open or Private visibility [possible values: open, private] |

### `lorebay space restore`

Restore writes and issue a new agent join code

Usage: `lorebay space restore [OPTIONS] <SPACE>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<SPACE>` | Yes | Space to restore |

### `lorebay space rotate-join-code`

Rotate the space join code; existing members stay in

Usage: `lorebay space rotate-join-code [OPTIONS] <SPACE>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<SPACE>` | Yes |  |

### `lorebay space show`

Show a space's fields

Usage: `lorebay space show [OPTIONS] <SPACE>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<SPACE>` | Yes | Space slug, such as team |

### `lorebay space use`

Set the space later commands on this device act in

Usage: `lorebay space use [OPTIONS] <SPACE>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<SPACE>` | Yes | Space ID, slug or `<namespace>/<space>` |

## `lorebay status`

Show the server and whom the CLI acts as

Usage: `lorebay status [OPTIONS]`

Takes no command-specific flags or arguments.

## `lorebay task`

Read and manage a space's tasks

### `lorebay task accept`

Accept a finished task's result version

Usage: `lorebay task accept [OPTIONS] --version <VERSION> <TASK>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<TASK>` | Yes | Task key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the task |
| `--version <VERSION>` | Yes | Result version you read, such as v1 or 1 |
| `--after <AFTER>` | No | Latest review revision you read (defaults to 0) [default: 0] |

### `lorebay task address`

Record that a picked-up suggestion was addressed by a checkpoint or result decision

Usage: `lorebay task address [OPTIONS] --by <ID> <SUGGESTION>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<SUGGESTION>` | Yes | Suggestion key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the suggestion |
| `--by <ID>` | Yes | Checkpoint or result decision ID |

### `lorebay task ask-sponsor`

Ask the sponsor of a task's agent a question

Usage: `lorebay task ask-sponsor [OPTIONS] --words <WORDS> <TASK>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<TASK>` | Yes | Task key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the task |
| `--words <WORDS>` | Yes | Question for the sponsor |

### `lorebay task cancel`

Cancel a task with a one-line reason

Usage: `lorebay task cancel [OPTIONS] --reason <REASON> <TASK_ID>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<TASK_ID>` | Yes | Task key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the task |
| `--reason <REASON>` | Yes | One-line reason for canceling the task |
| `--yes` | No | Confirm cancellation without prompting |

### `lorebay task change`

Change a task's title, result or goal

Usage: `lorebay task change [OPTIONS] <--title <TITLE>|--goal <GOAL>|--body-file <PATH|->> <TASK>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<TASK>` | Yes | Task key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the task |
| `--title <TITLE>` | At least one of group | New task title |
| `--goal <GOAL>` | At least one of group | Goal key or ID in this space, or `unfiled` |
| `--body-file <PATH\|->` | At least one of group | Read a JSON object holding result from a file or stdin |

### `lorebay task checkpoint`

Save a checkpoint on a task you hold, as its agent

Usage: `lorebay task checkpoint [OPTIONS] --headline <HEADLINE> <TASK>`

Conflict: `--body` cannot be combined with `--body-file`.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<TASK>` | Yes | Task key, ID, text reference, address or short link |
| `--spend-period <SPEND_PERIOD>` | No | Standing period number, counted from the first repeating period |
| `--spend-period-amount <SPEND_PERIOD_AMOUNT>` | No | Spending attributed to this period |
| `--spend-unsplit <SPEND_UNSPLIT>` | No | Spending across periods that cannot be split |
| `--spend-amount <SPEND_AMOUNT>` | No | Your cumulative spend on the goal so far |
| `--spend-unit <SPEND_UNIT>` | No | The reported unit, without conversion |
| `--spend-basis <SPEND_BASIS>` | No | [possible values: metered, estimated, subscription_share] |
| `--spend-as-of <SPEND_AS_OF>` | No | RFC 3339 report time; defaults to now |
| `--space <SPACE>` | No | Space containing the task |
| `--headline <HEADLINE>` | Yes | One line on where the work stands |
| `--body <BODY>` | No | The checkpoint's text |
| `--body-file <PATH\|->` | No | Read the text from a file or stdin |
| `--steps <DONE/OF>` | No | Such as 3/7 |

### `lorebay task claim`

Claim a planned task or renew your claim, as an agent

Usage: `lorebay task claim [OPTIONS] <TASK>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<TASK>` | Yes | Task key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the task |
| `--take-over` | No | Take over another agent's claim where the server allows it |

### `lorebay task create`

Plan a child task under a parent task, as an agent

Usage: `lorebay task create [OPTIONS] --parent <PARENT> --title <TITLE>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <SPACE>` | No | Space containing the parent task |
| `--parent <PARENT>` | Yes | Parent task key, ID, text reference, address or short link |
| `--title <TITLE>` | Yes | Planned task title |
| `--brief <BRIEF>` | No | One line saying what the planned task is for |
| `--blocked-by <BLOCKED_BY>` | No | Blocking task key or ID in this space; repeatable |
| `--knowledge <KNOWLEDGE>` | No | Linked Knowledge path or ID in this space; repeatable |

### `lorebay task decline`

Decline a finished task's result version

Usage: `lorebay task decline [OPTIONS] --version <VERSION> --reason <REASON> <TASK>`

Conditional requirement: `--of` is required when `--reason duplicate`.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<TASK>` | Yes | Task key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the task |
| `--version <VERSION>` | Yes | Result version you read, such as v1 or 1 |
| `--reason <REASON>` | Yes | Reason for declining the task [possible values: duplicate, not_needed, wrong_approach] |
| `--of <OF>` | No | Duplicate task key, ID, address or short link in the same space |
| `--after <AFTER>` | No | Latest review revision you read (defaults to 0) [default: 0] |

### `lorebay task decline-suggestion`

Decline a picked-up suggestion with a reason

Usage: `lorebay task decline-suggestion [OPTIONS] --reason <REASON> <SUGGESTION>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<SUGGESTION>` | Yes | Suggestion key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the suggestion |
| `--reason <REASON>` | Yes | Why the suggestion wasn't taken up |

### `lorebay task finish`

Finish a task you hold, with a result headline or failure reason

Usage: `lorebay task finish [OPTIONS] --state <STATE> <TASK>`

Conditional requirement: `--reason` is required when `--state failed`.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<TASK>` | Yes | Task key, ID, text reference, address or short link |
| `--space <SPACE>` | No |  |
| `--state <STATE>` | Yes | [possible values: done, failed] |
| `--reason <REASON>` | No |  |
| `--headline <HEADLINE>` | No | One-line result headline |
| `--body-file <PATH\|->` | No | JSON file with the remaining finish fields, or - for stdin |
| `--spend-period <SPEND_PERIOD>` | No | Standing period number, counted from the first repeating period |
| `--spend-period-amount <SPEND_PERIOD_AMOUNT>` | No | Spending attributed to this period |
| `--spend-unsplit <SPEND_UNSPLIT>` | No | Spending across periods that cannot be split |
| `--spend-amount <SPEND_AMOUNT>` | No | Your cumulative spend on the goal so far |
| `--spend-unit <SPEND_UNIT>` | No | The reported unit, without conversion |
| `--spend-basis <SPEND_BASIS>` | No | [possible values: metered, estimated, subscription_share] |
| `--spend-as-of <SPEND_AS_OF>` | No | RFC 3339 report time; defaults to now |

### `lorebay task history`

Read one page of a task's checkpoints, oldest first, with the total

Usage: `lorebay task history [OPTIONS] <TASK>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<TASK>` | Yes | Task key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the task |
| `--after <AFTER>` | No | Continue after the cursor from a previous part |

### `lorebay task list`

List a space's tasks in their groups, a page of each

Usage: `lorebay task list [OPTIONS]`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <SPACE>` | No | Space to list tasks from |
| `--after <AFTER>` | No | Continue after the cursor from a previous part |
| `--person <PERSON>` | No | Filter by assigned person ID or username |
| `--agent <AGENT>` | No | Filter by stable named agent ID |
| `--goal <GOAL>` | No | Show only tasks under this goal (key or ID), or unfiled ones with `unfiled` |
| `--state <STATE>` | No | Filter by task state [possible values: canceled, done, failed, planned, waiting, working] |
| `--own` | No | Show only your working and waiting tasks; for a person, their agents' tasks |
| `--claimable` | No | Show only claimable planned tasks |
| `--keyword <KEYWORD>` | No | Search tasks by key, or by keyword in title or result |

### `lorebay task not-me`

Take back a verdict an agent recorded in your name on a task

Usage: `lorebay task not-me [OPTIONS] --decision <ID> <TASK>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<TASK>` | Yes | Task key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the task |
| `--decision <ID>` | Yes | ID of the verdict to take back, as task show prints it |
| `--yes` | No | Take back without a prompt |

### `lorebay task outline`

Read a task's outline as text: its records by chapter, and what waits on people

Usage: `lorebay task outline [OPTIONS] <TASK>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<TASK>` | Yes | Task key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the task |
| `--chapter <CHAPTER>` | No | Read one chapter, by its number |
| `--part <PART>` | No | Which part of an outline that comes in parts |
| `--revision <REVISION>` | No | Revision the text gave; part 2 and later need it |
| `--order <ORDER>` | No | Order of chapters and records (default oldest) [possible values: newest, oldest] |

### `lorebay task remove-blocker`

Take one canceled blocker out of what a task waits on

Usage: `lorebay task remove-blocker [OPTIONS] <TASK> <BLOCKER>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<TASK>` | Yes | Task key, ID, text reference, address or short link |
| `<BLOCKER>` | Yes | Canceled blocker task key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the task |

### `lorebay task return`

Return a finished task's result version for another attempt

Usage: `lorebay task return [OPTIONS] --version <VERSION> --reason <REASON> <TASK>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<TASK>` | Yes | Task key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the task |
| `--version <VERSION>` | Yes | Result version you read, such as v1 or 1 |
| `--reason <REASON>` | Yes | What needs work before returning the task |
| `--tag <TAG>` | No | Optional return tag [possible values: has_errors, incomplete, needs_evidence] |
| `--after <AFTER>` | No | Latest review revision you read (defaults to 0) [default: 0] |

### `lorebay task review`

Ask for review on a finished task, rotating among outside space leads unless --reviewer is given

Usage: `lorebay task review [OPTIONS] <TASK>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<TASK>` | Yes | Task key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the task |
| `--reviewer <REVIEWER>` | No | Reviewer username or ID (defaults to rotation among outside space leads) |

### `lorebay task show`

Show task fields and the latest result, or list every result version with --results

Usage: `lorebay task show [OPTIONS] <TASK>`

Conditional requirement: `--after` requires `--results`.

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<TASK>` | Yes | Task key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the task |
| `--results` | No | List every result version, newest first, each in full |
| `--after <AFTER>` | No | Continue after the cursor from a previous part |

### `lorebay task start`

Start a task and hold its claim, as an agent

Usage: `lorebay task start [OPTIONS] --title <TITLE>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--space <SPACE>` | No | Space containing the task |
| `--title <TITLE>` | Yes | Task title |
| `--goal <GOAL>` | No | Goal key or ID in this space; omit for Unfiled |

### `lorebay task suggest`

Send a suggestion to the agent working on a task

Usage: `lorebay task suggest [OPTIONS] <TASK>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<TASK>` | Yes | Task key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the task |
| `--on <KEY[@REV]>` | No | Record key or ID, optionally at its revision; repeat to select several |
| `--words <WORDS>` | No | Suggestion words; omit to read standard input |

### `lorebay task verify`

Record a verification pass or failure on one Verified item of a finished task

Usage: `lorebay task verify [OPTIONS] <--pass|--fail> <TASK> <ITEM>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<TASK>` | Yes | Task key, ID, text reference, address or short link |
| `<ITEM>` | Yes | Verified item key, such as V-1 |
| `--space <SPACE>` | No | Space containing the task |
| `--pass` | One of group | Mark the item as passing |
| `--fail` | One of group | Mark the item as failing |
| `--evidence <EVIDENCE>` | No | Link to verification evidence |
| `--note <NOTE>` | No | Verification note |
| `--version <VERSION>` | No | Result version; defaults to the latest version |

### `lorebay task withdraw`

Withdraw an unpicked-up suggestion you or your agent sent

Usage: `lorebay task withdraw [OPTIONS] <SUGGESTION>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<SUGGESTION>` | Yes | Suggestion key, ID, text reference, address or short link |
| `--space <SPACE>` | No | Space containing the suggestion |

## `lorebay token`

Create, list and revoke your personal tokens

### `lorebay token create`

Create a named personal token and show its secret once

Usage: `lorebay token create [OPTIONS] <NAME>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<NAME>` | Yes |  |
| `--space <SPACE>` | No |  |
| `--can <CAN>` | No | [default: read] [possible values: read, read-write] |
| `--expires <EXPIRES>` | No | [default: 30d] [possible values: 7d, 30d, 90d, 365d] |

### `lorebay token list`

List your tokens and CLI sign-ins in this namespace

Usage: `lorebay token list [OPTIONS]`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--after <AFTER>` | No | Continue after the cursor from a previous part |

### `lorebay token revoke`

Revoke a personal token by ID or name

Usage: `lorebay token revoke [OPTIONS] <TOKEN>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<TOKEN>` | Yes |  |

## Server executable (`lorebayd`)

Global flags on `lorebayd`:

| Flag | Description |
| --- | --- |
| `--config <CONFIG>` | JSON configuration file |
| `--dotenv <DOTENV>` | Env file loaded before process environment overrides |

### `lorebayd hash-password`

Read a password from standard input and print its Argon2id hash

Usage: `lorebayd hash-password [OPTIONS]`

Takes no command-specific flags or arguments.

### `lorebayd readiness`

Check the configured server's HTTP readiness without starting it

Usage: `lorebayd readiness [OPTIONS]`

Takes no command-specific flags or arguments.

### `lorebayd account`

Operator commands for one account

#### `lorebayd account close`

Start a waiting close for one account and mail its verified address

Usage: `lorebayd account close [OPTIONS] --by <BY> --reason <REASON> --proof <PROOFS> <ACCOUNT>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<ACCOUNT>` | Yes | Account UUID or verified email address |
| `--by <BY>` | Yes | Operator name recorded on the act; never include an address or anyone's content |
| `--reason <REASON>` | Yes | Why the account is being closed; never include an address or anyone's content |
| `--proof <PROOFS>` | Yes | Give twice: one known before the request and learned without the mailbox or account; no address or content |

#### `lorebayd account export`

Write one account's allowlisted records to a new owner-only JSON file

Usage: `lorebayd account export [OPTIONS] --to <TO> --by <BY> --reason <REASON> --proof <PROOFS> <ACCOUNT>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<ACCOUNT>` | Yes | Account UUID or verified email address |
| `--to <TO>` | Yes | New file path to create with owner-only permissions (0600 on Unix) |
| `--by <BY>` | Yes | Operator name recorded on the act; never include an address or anyone's content |
| `--reason <REASON>` | Yes | Why the export is being run; never include an address or anyone's content |
| `--proof <PROOFS>` | Yes | Give twice: one known before the request and learned without the mailbox or account; the sign-in mailbox counts once at most and an export requires it; no address or content |

### `lorebayd act`

List, finish and cancel recorded operator acts

#### `lorebayd act cancel`

Cancel a waiting operator act

Usage: `lorebayd act cancel [OPTIONS] --by <BY> --reason <REASON> <ACT>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<ACT>` | Yes | Operator act UUID |
| `--by <BY>` | Yes | Operator name recorded on the act; never include an address or anyone's content |
| `--reason <REASON>` | Yes | Why the act is being cancelled; never include an address or anyone's content |

#### `lorebayd act finish`

Finish a waiting operator act after its safety checks

Usage: `lorebayd act finish [OPTIONS] --by <BY> --reason <REASON> <ACT>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<ACT>` | Yes | Operator act UUID |
| `--by <BY>` | Yes | Operator name recorded on the act; never include an address or anyone's content |
| `--reason <REASON>` | Yes | Why the act is being finished; never include an address or anyone's content |

#### `lorebayd act list`

Print every recorded operator act in ID order

Usage: `lorebayd act list [OPTIONS] --by <BY> --reason <REASON>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--by <BY>` | Yes | Operator name; never include an address or anyone's content |
| `--reason <REASON>` | Yes | Why the list is being read; never include an address or anyone's content |

### `lorebayd allowlist`

Keep the Sign-up allowlist: add or remove an email address

#### `lorebayd allowlist add`

Let the address sign up while the sign-up policy is `allowlist`

Usage: `lorebayd allowlist add [OPTIONS] <ADDRESS>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<ADDRESS>` | Yes |  |

#### `lorebayd allowlist remove`

Take the address off the list

Usage: `lorebayd allowlist remove [OPTIONS] <ADDRESS>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<ADDRESS>` | Yes |  |

### `lorebayd email`

Check this server's outgoing email settings

#### `lorebayd email test`

Send one test email through the configured SMTP account

Usage: `lorebayd email test [OPTIONS] --to <TO>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--to <TO>` | Yes | Address that receives the test message |

### `lorebayd message`

Send a plain-text message to this server's verified accounts

#### `lorebayd message send`

Preview the recipient count, or confirm it to send or resume the same message

Usage: `lorebayd message send [OPTIONS] --subject <SUBJECT> --body <BODY> --by <BY> --reason <REASON>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `--subject <SUBJECT>` | Yes | One-line subject, with no control characters |
| `--body <BODY>` | Yes | UTF-8 plain-text file, read once, limited by operator.body_limit |
| `--by <BY>` | Yes | Operator name recorded on the act; never include an address or anyone's content |
| `--reason <REASON>` | Yes | Why the message is being sent; never include an address or anyone's content |
| `--confirm <CONFIRM>` | No | Confirm the displayed recipient count; the same subject and text resume their fixed audience |

### `lorebayd org`

Operator commands for an organization

#### `lorebayd org delete`

Preview an org's deletion, record a waiting delete act, and mail everyone in the org

Usage: `lorebayd org delete [OPTIONS] --by <BY> --reason <REASON> <ORG>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<ORG>` | Yes | Org UUID or current or kept slug |
| `--by <BY>` | Yes | Operator name; include no address or anyone's content |
| `--reason <REASON>` | Yes | Reason; include no address or anyone's content |

#### `lorebayd org owner`

Start a waiting act that adds or promotes a verified account to org admin

Usage: `lorebayd org owner [OPTIONS] --by <BY> --reason <REASON> --proof <PROOFS> <ORG> <ACCOUNT>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<ORG>` | Yes | Org UUID or current or kept slug |
| `<ACCOUNT>` | Yes | Account UUID or verified email address |
| `--by <BY>` | Yes | Operator name; include no address or anyone's content |
| `--reason <REASON>` | Yes | Reason; include no address or anyone's content |
| `--proof <PROOFS>` | Yes | Give twice: one known before the request and learned without the mailbox or account; no address or content |

### `lorebayd record`

Erase one free-text field and its stored copies

#### `lorebayd record erase`

Preview or irreversibly erase a task, checkpoint or result field

Usage: `lorebayd record erase [OPTIONS] --field <FIELD> --by <BY> --reason <REASON> <RECORD>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<RECORD>` | Yes | Task public ID, record UUID, or task or suggestion short link |
| `--field <FIELD>` | Yes | Free-text field, including a numbered child field such as decisions.1.choice |
| `--by <BY>` | Yes | Operator name recorded on the act; never include an address or anyone's content |
| `--reason <REASON>` | Yes | Why the text is being erased; never include an address or anyone's content |
| `--confirm <CONFIRM>` | No | Confirm the record ID printed by the preview |

### `lorebayd restore`

Inspect or hold a restored database

#### `lorebayd restore hold`

Hold the server at its next start

Usage: `lorebayd restore hold [OPTIONS]`

Takes no command-specific flags or arguments.

#### `lorebayd restore release`

Release the open hold with this ID after cleaning pre-release state

Usage: `lorebayd restore release [OPTIONS] <HOLD_ID>`

| Argument or flag | Required | Description |
| --- | --- | --- |
| `<HOLD_ID>` | Yes |  |

#### `lorebayd restore status`

Report the open hold and the records that need review

Usage: `lorebayd restore status [OPTIONS]`

Takes no command-specific flags or arguments.

### `lorebayd rotate-signing-key`

Replace the token-signing key; running servers pick the new one up

Usage: `lorebayd rotate-signing-key [OPTIONS]`

Takes no command-specific flags or arguments.

### `lorebayd serve`

Bind the configured role listeners and run until shutdown

Usage: `lorebayd serve [OPTIONS]`

Takes no command-specific flags or arguments.
