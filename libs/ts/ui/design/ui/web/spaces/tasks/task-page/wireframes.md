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

## Task page, waiting on a person

Harbor asks Elena when to send the launch email. Waiting on you gives the answer on the same card. A wait on Miles appears in status.
The hint about Elena's chat sits under her decision actions, including in
the open phone sheet.

Story: Task page, waiting on a person.

- Question open on a phone
- Ask-first approval
- Waiting on a question and an approval
- Waiting on a question and an approval on a phone

## Task page, a result waiting for review

The result is the page. T-19 opens Crew FAQ in Changes, with one row of files above it: each file is a tab with its count of asks, and Changes | Whole file sits at the row's end. Harbor's asks sit in a 300px margin beside the passages they are about, each with the same number as the mark on its passage; where the column is narrower than 964px, they sit under their passage. Under the title, one review bar holds Harbor's line and how long ago it asked, the asks count, the checks summary and `Review`. The asks count brings the next ask into view and focuses it. `Review` opens one dialog with Tested and the verdicts (`Accept version N`, `Request changes…`, `Decline…`) for an eligible decider, keeping the target version visible and showing acceptance rules when a Contributor's own agent produced the result. Request changes requires a single-line reason up to 2,000 characters and an optional tag; Decline requires a reason choice (or non-self `T-n` task key on duplicate). Details and History sit at the end of the title row; Details opens a drawer with the record, reviewer notes, earlier verdicts and every file, and History opens How it got here.

On a phone the page scrolls under the title, with the agent and the version above the files as chips. The notes sit under their passage, and the dock opens Review at thumb reach. Closing a verdict restores focus to the updated status or task menu. In the side panel the result reads in one narrow column and the decision is pinned under the task.

Story: Task page, a result waiting for review.

[Submitted files and newer copies](../../files/task-files/wireframes.md#a-tasks-files-1).

## Check a Verified item

The checks summary (the pips and how many items were checked) opens Tested under it: a popover on a computer, a tall sheet on a phone. Tested shows Checked, Claimed pass, Not run, or Failed for each row, with every saved check outcome, its actor, time, link, and note underneath, and None stated when empty. Check this opens from the row with its V-key shown on focus, on the latest version only. Pass can reuse the item’s own usable evidence link or send a new link or note; Fail sends that link explicitly or requires typed evidence or a note. Open state and draft notes stay scoped to task, version, and item so V-1 never carries across attempts.

Story: Check a Verified item.

## Tested from the review bar

The checks summary in the review bar opens Tested in place, with the reader still in view behind it. A long list scrolls inside the popover.

Story: Tested open · an item open.

## Request changes

The current version’s decision takes a reason and says when Harbor receives it.

Story: Request changes.

## Task page, delivered with no review

Lark delivers the launch week summary to Elena, and the summary is the page. Under the title, in place of the review bar, the No review asked card offers `Accept result` (`Accept version N` for live versioned results) and `Ask for review` to a reader who may accept, while `More` retains allowed verdict actions (including `Accept result…` on `No reviewer yet` and unassigned `To review` tasks). The checks summary sits under the status line.

Story: Task page, delivered with no review.

## Task page, returned

Elena’s reason appears in status. Miles can copy the next-attempt prompt. The task menu (`More`) gives `Accept result…` (for a reader who may accept) and `Decline…` allowed for the current version on page, panel, and phone.

Story: Task page, returned.

## Task page, failed

Harbor reports why the Crew launch preview failed. The result gives what it tried, what it needs and the next step. Miles can copy the retry prompt.

Story: Task page, failed.

## Task page, canceled

Priya’s reason, the task that superseded the partner one-pager, its partial result and its side effects appear in the record.

Story: Task page, canceled.

## Cancel a task

An eligible sponsor, owner or admin gives a reason and confirms after reading the consequences.

Story: Cancel a task.

## Phone, a result waiting for review

Crew FAQ opens with the agent, the version and the files as chips above the text. The ask sits under its passage and the checks summary sits in the line of facts. The dock opens Review with Tested and the verdicts stacked at thumb reach.

Story: Phone, a result waiting for review.

## Phone, a wide table

A table wider than the screen scrolls inside its own frame and fades at the edge where more of it follows.

Story: A done task with a Markdown result on a phone.

## Review as a Viewer

A Viewer sees the full result, attempt context, standing review state, and every saved check outcome with links and notes across page, panel, and phone without Check this or verdict controls.

Story: Review as a Viewer.

## Compare attempts

Switching between saved versions updates the selected attempt, maker, time, deliverables, Details, Tested outcomes, standing review state, and earlier verdicts together, and lets two agents on separate attempts be compared cleanly.

Story: Compare attempts.

## A new attempt in progress

When rework is underway, Attempt 2 shows the return reason and tag beside the active workspace while the selector lets readers inspect Version 1 and record checks on the latest saved result without replacing it with the live draft.

Story: A new attempt in progress.

## Check could not be saved

Submitting Check this locks the form while saving, then keeps typed evidence or note text and focuses the inline error if saving fails so the reader can retry in place.

Story: Check could not be saved.

## Decline a duplicate

Decline lets the reader choose `Duplicate of T-n` and enter another task key in the same space. Invalid or inaccessible task keys keep the input open and show the refusal beside the duplicate field so the key can be corrected in place.

Story: Decline a duplicate.

## Someone else decided

If another reviewer already decided the same result version, submitting a competing verdict closes the losing form and displays the server’s naming sentence beside the task status across page and panel updates.

Story: Someone else decided.

## A newer result arrived

If a newer result version arrived while reading an older version, attempting to decide preserves the server’s version sentence and offers `Review version N` (`Review latest version`) without silently replaying the verdict onto the newer result.

Story: A newer result arrived.
