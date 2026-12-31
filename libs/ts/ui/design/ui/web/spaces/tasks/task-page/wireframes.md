# Task page

The Task page screen's states and their Storybook stories. [Tasks screens](../overview.md) explains the marks they use.

## Task page, planned

Scout’s supplier-list brief leads. Its dependencies and linked Knowledge follow.

Story: Task page, planned.

## Not in force

The Working task's status gives “G-7 is not started: agents wait
until Sam approves it”. The Goal fact links to the proposed G-7 record.
The flag is given only on the task page.

- Working · goal not in force
- Working · goal not in force · phone

## Task page, working

Harbor’s latest interview-email checkpoint leads one block with its progress, Live view and Suggest. The task menu gives the stopping actions.

Story: Task page, working.

## Sub-tasks

A task lists the tasks planned under it below its work, each with its title,
state and agent, if any, open ones first, then a line such as “and 2 more”. A
sub-task's facts name the task it is part of.

- Working · sub-tasks
- Working · sub-tasks on a phone
- Planned · sub-task
- Planned · sub-task on a phone

## Task page, waiting on a person

Harbor asks Elena when to send the launch email. Waiting on you gives the answer on the same card. A wait on Miles appears in status.
The hint about Elena's chat sits under her decision actions, including in
the open phone sheet.

Story: Task page, waiting on a person.

- Question open on a phone
- Ask-first approval
- Waiting on a question and an approval
- Waiting on a question and an approval on a phone

## Open non-blocking questions on a working task

A question asked from a task without blocking leaves the task Working. Every
open request asked from the task is listed, blocking ones first; the first is
shown as the ask (labeled "Open question" when non-blocking) and any other
requests appear in Facts marked "Doesn’t block task".

- Working task with open non-blocking question
- Working task with open non-blocking question · phone

## Task page, a result waiting for review

The result is the page. T-19 opens Crew FAQ with one row of files above it: each file is a tab with its count of asks. Harbor's asks sit in a 300px margin beside the passages they are about, each with the same number as the mark on its passage; where the column is narrower than 964px, they sit under their passage. Directly under the result sits a sticky footer holding any hidden-text warning, the checks line (`1 of 3 checked`, auto-opened when a check failed, or `No checks were agreed`) and the two equal buttons: `Ask for changes` and the main button (`Read the rest` until every required part has been on the page, then `Looks good`). `Ask for changes` opens the sheet focused on its reason field (`What should change?`) with `Send to Harbor` and a quiet `Decline` line. `More` retains `Review` (the full choice sheet with `Looks good` or `Accept version N`, `Ask for changes`, `Decline`), `Ask for changes…` and `Decline…`. `Sub-tasks`, `Files`, `Earlier versions`, `Activity N` and `Details` sit below as closed lines (empty sections are omitted).

On a phone the page draws one sticky 56px head line: icon-only Back arrow (`Back to Tasks`), single-line 22px serif title with ellipsis, and `More` (which opens a sheet including `Details`). Waiting questions, approvals, and results to check hide the shell bottom tab bar. A question or approval centers its agent mark (with tool badge), space context, and Fraunces question or approval figure in the free height above up to two stacked 48px buttons and a quiet centered `See details` line; `More answers`, free-text write-in, and `Decline` open the full existing request controls in a bottom sheet. A result to check shows the agent mark, headline, open file name with `1 of N`, and a clipped fading paper preview above the centered checks line, stacked full-width buttons (`Read the rest` independent of acceptance rights → `Looks good`, over `Ask for changes`), and `See details`. On wide desktop pages (≥1000px), the main column (740px) sits beside a 304px side column separated by a 64px gap and hairline, with the breadcrumb aligned to the combined outer edges (1108px) and empty side regions omitted so the first block and side column start level. In the side panel the result reads in one narrow column with the same inline checks line and decision buttons, and a failed task renders one `Copy prompt` and one `Show the prompt` card.

Story: Task page, a result waiting for review.

[Submitted files and newer copies](../../files/task-files/wireframes.md#a-tasks-files-1).

## Check a Verified item

The checks line (pips and how many items were checked) opens the checks inline above the decision buttons on desktop and phone, and opens by itself when a check fails. It shows Checked, Claimed pass, Not run, or Failed for each row, with every saved check outcome, its actor, time, link, and note underneath, and `No checks were agreed` when empty. Check this opens from the row on the latest version only. Check keys are listed in Details under Verified. Pass can reuse the item’s own usable evidence link or send a new link or note. Fail sends that link explicitly or requires typed evidence or a note. Open state and draft notes stay scoped to task, version, and check.

The verdict field aligns with the evidence above it. On desktop, the two framed actions share a row with **Cancel** first. On a phone, the form previews up to three lines of the deciding evidence or note above **Show all**. **Record pass** or **Record failure** sits above **Cancel**. The actions share a width, and the keyboard order follows their placement.

Story: Check a Verified item.

## Tested from the review bar

The checks line opens the checks inline above the decision buttons with the result still in view.

Story: Tested open · an item open.

## Request changes

`Ask for changes` opens a centered 560px sheet with the reason field, the tags Incomplete, Needs evidence and Has errors, the hint `Harbor gets your words at its next call.` and a quiet `Decline` line. The equal-width `Cancel` and `Ask for changes` actions span the foot. The main action needs a written reason.

Story: Request changes.

## Request changes, agent gone

The sheet says `Harbor is disconnected. Another agent takes the next attempt.` in plain text above the reason. The closed `More` row holds tags and `Decline`. The review's acceptance choice says `Closes this review.`

## Request changes, agent gone on a phone

The same sentence stays visible above the reason in a bottom sheet with a handle. Full-width 48px actions stack with `Ask for changes` above `Cancel`.

## Compact verdict, agent gone

The result page shows the disconnected-agent sentence above the verdict actions in its compact review bar.

## Compact verdict, agent gone on a phone

The same line stays above the stacked verdict actions on the result page.

## Decline

The review sheet opens with Decline chosen. Its row opens the reason chips Duplicate of…, Not needed and Wrong approach, and the duplicate task key when Duplicate of… is chosen. `Decline` is in the danger style and stays disabled until a reason is chosen (and, for a duplicate, another task key is valid), with `Choose why to decline this result.` below it while no reason is chosen and `Enter another task’s key, such as T-41.` below it while the duplicate key is empty (or under the field once an invalid key is typed).

Story: Decline.

## Task page, delivered with no review

Lark delivers the launch week summary to Elena, and the summary is the page. When the result also brings files, Summary leads the files row and is chosen at first, so the summary comes back after any file. A finished task reads Done, here and on the list. Under the result sits the same guarded decision bar (`Ask for changes` and `Read the rest` → `Looks good`, checks line and hidden-text warning), while `Ask for review` stays available when another reviewer exists and `More` retains allowed verdict actions. When nobody else can review, a line above the actions reads `No one else can review here yet`. The page has one Back: on a phone, Back to Tasks, also in the side panel.

Story: Task page, delivered with no review.

## Task page, returned

Elena’s reason appears in status. Miles can copy the next-attempt prompt from a card headed `Next attempt`, never `Waiting on you`. The task menu (`More`) gives Review, `Accept result…` (for a reader who may accept) and `Decline…` allowed for the current version on page, panel, and phone. Each action opens the review sheet with that verdict chosen.

Story: Task page, returned.

## Task page, returned, agent gone

The reviewer's reason and Returned status stay in view. `Needs a look` shows the disconnected-agent sentence and offers `Copy prompt` to members who can write. The prompt identifies the task and carries the reviewer's reason. If the original sponsor can still write, the prompt identifies whose agent can claim. Review and More retain the verdicts this reader may record.

## Task page, returned, agent gone on a phone

The reason and `Needs a look` sit above `Copy prompt` and `Open result`. Members with read access see the reason and the disconnected-agent sentence. More gives eligible reviewers their verdict actions.

## Task page, failed

Harbor reports why the Crew launch preview failed. The result gives what it tried, what it needs and the next step. Miles can copy the retry prompt from a card headed `Next step` (or the task's single `Copy prompt` / `Show the prompt` card in the panel and desktop page), never `Waiting on you` and never `Try again` (which is reserved for reloading an unavailable version). On a phone the failure reason and relative age (`Failed 1 day ago`) sit centered above `Copy prompt` (or `Ask Miles to start a new task` for eligible colleagues) and `See details`, with `What happened` and `Show the prompt` inside Details.

Story: Task page, failed.

## Task page, canceled

Priya’s reason, the task that superseded the partner one-pager, its partial result and its side effects appear in the record.

Story: Task page, canceled.

## Cancel a task

The dialog shows the consequences before an eligible sponsor, owner or admin
enters a reason and presses Cancel task. If someone else cancels the task, the
dialog says its sponsor is told why.

Story: Cancel a task.

## Goal

On the Goal row of a Working, Waiting or Done task, the task's person, Owner or Admin chooses Unfiled or an Active goal. Choosing applies at once, and a refusal appears below the row.

- Task page, working, goal picker
- Task page, working, goal picker on a phone

## Phone, a result waiting for review

Crew FAQ opens under one sticky 56px head line: icon-only Back arrow (`Back to Tasks`), single-line 22px serif title, and the task menu, with no shell header, space section tabs, or bottom tab bar. The identity row, headline, open file name with `1 of N`, and clipped fading paper preview fill the middle; an overflowing preview exposes `Read the rest` in the foot independently of acceptance rights. Directly below sit the centered checks line, stacked full-width 48px buttons (`Read the rest` → `Looks good` over `Ask for changes`), and `See details` underneath. Expanded checks scroll with the result page.

Story: Phone, a result waiting for review.

## Phone, Tested

The checks line opens Tested inline above the decision buttons with each item and its evidence.

Story: Phone · Tested.

## Phone, the review sheet

A tall phone sheet headed with the task’s reference and name, then `Review version N`. Tested opens on its pips line. A check's verdict form opens inside its row and scrolls with the sheet body. The result verdicts are choice rows sized for touch, and the chosen result verdict opens its fields in place with a full-width submit at the sheet’s foot. The title stays in view above the sheet.

Story: Phone · the review sheet.

## Phone, the task menu

The task menu opens as a phone sheet holding History, copy link, cancel and every action the computer menu has, with Review when a result can be reviewed.

Story: Phone · the task menu.

## Returned · relayed verdict

The verdict shows the recording agent and the person's quoted words. That person can choose **Not me** beside the verdict. A confirmation shows every consequence from the server and offers **Take it back** and **Cancel**. When the consequences change, the confirmation shows the new words and asks again. After confirmation the task leaves Returned when the surviving verdict permits it.

## Returned · relayed verdict on a phone

The same action opens a bottom sheet with the consequences in one wrapping block. **Take it back** sits above **Cancel**.

## Accepted · relayed verdict without a request

Taking back an acceptance on a direct delivery leaves the result without that verdict and the version picker shows its refreshed state.

## Accepted · relayed verdict without a request on a phone

The version picker and the **Not me** sheet show the same state and consequences as on a computer.

## Earlier relayed verdict

In Details, **Earlier verdicts** gives each eligible verdict its own **Not me**. Taking back an earlier acceptance leaves the standing return and its action in place. Taking back the return can reopen the result review.

## Earlier relayed verdict on a phone

Details and the confirmation each open in a bottom sheet. Cancel returns to the verdict in Details.

## Taken-back verdicts seen by another reader

Earlier verdicts retain their quoted words and the record of who took them back, even when the task has only one result version. Only the person whose agent recorded the verdict receives the action.

## Taken-back verdicts seen by another reader on a phone

The Details sheet shows the same history with the quotes and take-back marks.

## Versions

The version switcher sits at the end of the files row on a computer, after Changes | Whole file and before Compare. It is named `Version N` and opens a popover of version rows newest first. Each row is bold `Version N` over `attempt N · review state · date`, with a check on the row on screen. Moving to an earlier version shows a neutral notice above the result, `Reading version 1 · version 2 is the latest`, with a ghost `Back to version 2`; Check this stays available only on the latest version.

If the selected result cannot be read, the task title and version picker stay available with the read error and **Try again**.

Story: Versions.

## Phone, versions

On a phone the version switcher sits inside `Details` (and in `More` under `Earlier versions`). It opens a sheet of the same version rows, ending with the `Show changes` switch (bound to the Changes mode) and a full-width `Compare version 1 and 2` action.

Story: Phone · versions.

## Compare two versions

Compare opens in place of the result with a toolbar in flow above the text: `[Version 1 ▾] ⇄ [Version 2 ▾]` · `3 changes` · Previous · Next · Done. Previous and Next move to the next changed row, both columns at once. At more than 560px the comparison runs in two aligned columns, older beside newer, with unchanged runs folded across both columns; at 560px or less it falls back to one inline difference. Done returns to the result.

Story: Compare two versions.

## Phone, a wide table

A table wider than the screen scrolls inside its own frame and fades at the edge where more of it follows.

Story: A done task with a Markdown result on a phone.

## Review as a Viewer

A Viewer sees the full result, attempt context, standing review state, and every saved check outcome with links and notes across page, panel, and phone without Check this or verdict controls. The version switcher remains available, and an earlier version carries the reading notice with a way back to the latest.

Story: Review as a Viewer.

## Compare attempts

The version switcher lists saved versions newest first with each attempt’s review state and date. Switching between saved versions updates the selected attempt, maker, time, deliverables, Details, Tested outcomes, standing review state, and earlier verdicts together, and lets two agents on separate attempts be compared cleanly. On an earlier version the notice names the latest version and offers `Back to version N`.

Story: Compare attempts.

The line under the task title names who answered and ends with Not me when the reader can take that verdict back. Details preserves the version, date, reason and relay information. An earlier verdict shows outcome, version and date on the first line, followed by who answered or took it back. Open the row to read the reply and provenance.

## A new attempt in progress

When rework is underway, Attempt 2 shows the return reason and tag beside the active workspace while the version switcher names the current attempt and lists Version 1 so readers can inspect it and record checks on the latest saved result without replacing it with the live draft.

Story: A new attempt in progress.

## Check could not be saved

Submitting Check this locks the form while saving, then keeps typed evidence or note text and focuses the inline error if saving fails so the reader can retry in place.

Story: Check could not be saved.

## Decline a duplicate

Decline lets the reader choose `Duplicate of T-n` and enter another task key in the same space. Invalid or inaccessible task keys keep the input open and show the refusal beside the duplicate field so the key can be corrected in place.

Story: Decline a duplicate.

## Someone else decided

If another reviewer already decided the same result version, submitting a competing verdict closes the losing form and, across page and panel updates, says under the status line that nothing new was recorded. The status line names who decided and how; until it does, the server’s naming sentence shows there instead.

Story: Someone else decided.

## A newer result arrived

If a newer result version arrived while reading an older version, the reading notice names the latest version and offers a way back, and attempting to decide preserves the server’s version sentence and offers `Review version N` (`Review latest version`) without silently replaying the verdict onto the newer result. Opening the review sheet returns to the latest version.

Story: A newer result arrived.

## Give to someone

A person with contributor access opens Give to someone from a Planned task’s
More menu. The dialog has a searchable teammate picker and an optional note.
Send offer becomes available once a teammate is selected.

## Phone, Give to someone

The task menu and the offer form open as sheets. The form keeps the selected
teammate and note visible if sending is refused.

## Give a task whose claim lapsed

The sponsor opens the same offer form from their Working task after its
claim lapses. Details show when the claim lapsed.

## Phone, Give a task whose claim lapsed

The Working task stays behind the offer sheet.

## Nobody else can take it

The offer dialog explains that nobody else in the space can take the task.
Send offer is disabled.

## Phone, Nobody else can take it

The sheet shows the same empty state and disabled action.

## Ask your agent to hand it over

While the sponsor’s agent holds a live claim, the dialog names the agent and
keeps the teammate picker. Selecting a teammate shows a prompt with their
username and ID, and the task’s address. The sponsor can copy it.

## Phone, Ask your agent to hand it over

The teammate picker and copy action are in the handover sheet. The prompt
wraps within the sheet.

## Planned, offered

The task facts show Offered to and the teammate’s current name. The fact
links to the offer question.

## Phone, Planned, offered

The offered state centers the agent mark, status, and reason; `Offered to` and the offer question link live in `Details`.

## Offer question

The recipient sees the offer with Take it and No thanks. The sender’s note
appears when present.

## Phone, Offer question

Two-option `optionOnly` offers show `Take it` and `No thanks` directly as stacked 48px buttons above `See details`; the note stays visible in the middle.

## Offer taken

The task facts show Taken by. The recipient sees a card with a claim prompt
for an agent connected in this space.

## Phone, Offer taken

The recipient can copy the claim prompt from the foot (`Copy prompt`); `Taken by` lives in `Details`.

## Offer taken, Connect your AI

The recipient has no connected agent that can claim the task in this space.
The task’s side column gives them the Connect your AI card.

## Phone, Offer taken, Connect your AI

The connection card sits below the task facts, with the task’s address to
open on a computer.

## Replaced result with a review waiting

The old request’s key and the newer result version sit in a stale notice above the task’s review. The new request’s key links to its own address.

## Replaced result without a review waiting

The stale notice names the old request and the newer result version when known. If no visible review is waiting, the notice ends there. A stale request whose result has no known replacement says it no longer applies. Any taken-back decision remains visible.
