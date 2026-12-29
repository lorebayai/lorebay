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

The result is the page. T-19 opens Crew FAQ in Changes, with one row of files above it: each file is a tab with its count of asks, and Changes | Whole file sits at the row's end. Harbor's asks sit in a 300px margin beside the passages they are about, each with the same number as the mark on its passage; where the column is narrower than 964px, they sit under their passage. Under the title, one review bar holds Harbor's line and how long ago it asked, the asks count, the checks summary and `Review`. The asks count brings the next ask into view and focuses it. `Review` opens one review sheet: a popover under Review on a computer, a tall sheet on a phone. Its heading names the version, a line with the pips and count opens Tested, and the verdicts sit as choice rows (`Looks good`, or `Accept version N` once there is more than one version, `Request changes`, `Decline`) for an eligible decider, with the acceptance rule in place of Accept when a Contributor's own agent produced the result. Request changes opens a reason with the tags Incomplete, Needs evidence and Has errors and requires words; Decline opens a reason choice and a duplicate task key for Duplicate of…. One submit names the chosen verdict (`Looks good` or `Accept version N`, `Send changes`, `Decline`) and stays hidden until a verdict is chosen. Details and History sit at the end of the title row; Details opens a drawer with the record, reviewer notes, earlier verdicts and every file, and History opens How it got here.

On a phone the page draws its own sticky header row (Back to Tasks, Details, More) instead of the shell header and space sections, then the title on one line where it fits, the facts line with the agent and the version, and the files as chips. The notes sit under their passage. While a review waits, the workspace dock holds `Waiting on you`, the asks count, the checks summary and a 44px `Review`; the page ends above it. Closing a verdict restores focus to the updated status or task menu. In the side panel the result reads in one narrow column and the decision is pinned under the task.

Story: Task page, a result waiting for review.

[Submitted files and newer copies](../../files/task-files/wireframes.md#a-tasks-files-1).

## Check a Verified item

The checks summary (the pips and how many items were checked) opens Tested under it: a popover on a computer, a tall sheet on a phone. Tested shows Checked, Claimed pass, Not run, or Failed for each row, with every saved check outcome, its actor, time, link, and note underneath, and None stated when empty. While nothing was tested, the page shows the summary and Tested only for a review waiting on the reader. Check this opens from the row with its V-key shown on focus, on the latest version only. Pass can reuse the item’s own usable evidence link or send a new link or note; Fail sends that link explicitly or requires typed evidence or a note. Open state and draft notes stay scoped to task, version, and item so V-1 never carries across attempts.

Story: Check a Verified item.

## Tested from the review bar

The checks summary in the review bar opens Tested in place, with the reader still in view behind it. A long list scrolls inside the popover.

Story: Tested open · an item open.

## Request changes

The review sheet opens with Request changes chosen. Its row opens the tags Incomplete, Needs evidence and Has errors, the required words field and the hint `Harbor gets your words at its next call.`; `Send changes` stays disabled until the words are written, with `Write what should change.` below it.

Story: Request changes.

## Decline

The review sheet opens with Decline chosen. Its row opens the reason chips Duplicate of…, Not needed and Wrong approach, and the duplicate task key when Duplicate of… is chosen. `Decline` is in the danger style and stays disabled until a reason is chosen (and, for a duplicate, another task key is valid), with `Choose why to decline this result.` below it while no reason is chosen and `Enter another task’s key, such as T-41.` below it while the duplicate key is empty (or under the field once an invalid key is typed).

Story: Decline.

## Task page, delivered with no review

Lark delivers the launch week summary to Elena, and the summary is the page. When the result also brings files, Summary leads the files row and is chosen at first, so the summary comes back after any file. A finished task reads Done, here and on the list. Under the title, in place of the review bar, a reader who may accept gets `Looks good` (`Accept version N` once there is more than one version) and `Ask for review`, with no heading over them, while `More` retains allowed verdict actions (including `Accept result…` on deliveries without an eligible reviewer and unassigned `To review` tasks). When nobody else can review, a line above the actions reads `No one else can review here yet`. The checks summary sits under the status line when something was tested, and reads `Not checked yet`, with no pips or count, while nothing of a finished task's was checked; a fact with nothing to say is left out. Once the result is accepted, `Not checked yet` there reads `See what was tested` and opens the same list, still headed `Not checked yet`. The page has one Back: on a phone, Back to Tasks, also in the side panel.

Story: Task page, delivered with no review.

## Task page, returned

Elena’s reason appears in status. Miles can copy the next-attempt prompt from a card headed `Next attempt`, never `Waiting on you`. The task menu (`More`) gives Review, `Accept result…` (for a reader who may accept) and `Decline…` allowed for the current version on page, panel, and phone. Each action opens the review sheet with that verdict chosen.

Story: Task page, returned.

## Task page, failed

Harbor reports why the Crew launch preview failed. The result gives what it tried, what it needs and the next step. Miles can copy the retry prompt from a card headed `Retry`, never `Waiting on you`.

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

Crew FAQ opens under its own sticky header row: Back to Tasks, Details as ⓘ and the task menu, with no shell header or space section tabs. The title sits on one line where it fits; the facts line shows the agent and the version, and the files sit as chips above the text. The ask sits under its passage. The dock holds `Waiting on you`, the asks count, the checks summary and a 44px `Review`; the page ends above the dock without covering its last line.

Story: Phone, a result waiting for review.

## Phone, Tested

The checks summary in the dock opens Tested as a tall sheet. Tested lists each item with its evidence, and while a review waits ends with a full-width `Review version N` that opens the review sheet.

Story: Phone · Tested.

## Phone, the review sheet

A tall phone sheet headed with the task’s reference and name, then `Review version N`. The pips line opens Tested, the verdicts are choice rows sized for touch, a chosen verdict opens its fields in place, and the submit sits full width at the sheet’s foot. The title stays in view above the sheet.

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

On a phone the version switcher sits in the facts line beside the agent and checks summary. It opens a sheet of the same version rows, ending with the `Show changes` switch (bound to the Changes mode) and a full-width `Compare version 1 and 2` action.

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

The task facts above the plan keep the recipient and offer question link.

## Offer question

The recipient sees the offer with Take it and No thanks. The sender’s note
appears when present.

## Phone, Offer question

The decision dock opens the offer question sheet with the note and both
choices.

## Offer taken

The task facts show Taken by. The recipient sees a card with a claim prompt
for an agent connected in this space.

## Phone, Offer taken

The recipient can copy the claim prompt from the dock. If another decision
has the dock, the claim prompt appears in a card beside the facts.

## Offer taken, Connect your AI

The recipient has no connected agent that can claim the task in this space.
The task’s side column gives them the Connect your AI card.

## Phone, Offer taken, Connect your AI

The connection card sits below the task facts, with the task’s address to
open on a computer.
