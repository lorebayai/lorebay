# Goal page

The Goal page screen's text wireframes, one state per heading. [Goals screens](../overview.md) explains the marks they use.

## A goal's page, active

G-1 as Elena Ortiz, its owner, sees it. One centered column (640px below
1000px; 740px main, 64px gap and 304px side rail from 1000px). State chip and
date sit under the title; the waiting card sits on top with equal-width buttons
(no facts sidebar and no tabs). The check bar and inline checks sit below the
card, with failed checks open by default. Closed folds hold Tasks (linking to
the Tasks list with this goal's tasks, no agent map), Activity, Budget, Earlier
weeks and Details. The ⋯ menu holds the rare actions the reader may take,
including History. The stop route opens from Budget (or Details when there is
no budget). On phones, a progress ring summarizes checks before the
phone summary and the path into individual checks.

Stories in Storybook

- A goal’s page, active
- Send-date question
- Send-date question · phone
- Two requests
- Change waiting
- How to stop
- How to stop as sponsor
- Pin a goal
- No comments yet
- Twelve comments

## A goal's page, sections open

G-1 with a check row open; on a phone the checks open in place from "See the
checks" as a flat list, and each opens as
[its own page](#a-check-on-a-phone). Check this opens inside the expanded
check row (and on the check's phone page). Activity holds the
latest update and doing-now line. Tasks opens the Tasks list filtered to this
goal, plus any questions, finished items and results (no agent map). Details
holds the terms, Ask before, pursuing agent, keys, wording versions and
history. Under Ask before, the owner can add an action agents must ask about
and choose who approves. The control carries “Agents ask before these;
Lorebay can't prevent the action.” Budget holds the spend figures when a
budget exists.

Stories in Storybook

- A goal’s page, sections open
- Updates
- Work
- Work on a phone
- Details
- Details · phone

## A goal's page, checks of every kind

The inline checks list shows target, judgment and pass/fail checks. A Target row
opens with the reading that sets the state, the newer readings and their
figure. A judgment row names its decider and gives other findings as
evidence. A token finding says “release-bot (Sam's token) says it passes”
and gives “Sam Ortiz via token release-bot” in its detail. On a phone each
check is a mark, its wording and one line, such as “Elena checked 117 ms,
at most 120 ms”.

Stories in Storybook

- A goal’s page, checks of every kind
- A goal’s page, checks of every kind, on a phone
- Judgment · named decider
- Finding through a token
- Finding through a token · phone

## A goal's page, no agent yet

G-1 just after Elena creates it. No agent yet is in status. The waiting card
offers the pursuit prompt or Connect your tool to the readers who may act. A
Viewer reads the status. On a phone, the action sits at the foot with "See
details" under it and no bottom dock.

Stories in Storybook

- A goal’s page, no agent yet
- Several agents
- Connect your tool
- Viewer
- A goal’s page, no agent yet, on a phone

## A goal's page on a phone

[Review the change](../change-card/wireframes.md#a-change-waiting-for-the-owner)
Stories in Storybook

- A goal’s page on a phone
- Review the change
- Pin a goal on a phone
- Twelve comments on a phone

## A check on a phone

A check's row opens a page in place of the goal's, not a new address.
“Checks” goes back to the list. The page gives the wording, the mark and
line, who wrote what, the target's figure, earlier findings, the proof to
look for and the check's number. Check this fills the width for readers who
may record a finding.

Stories in Storybook

- A check on a phone
- A target check on a phone

## A goal's page, proposed

A goal Harbor proposed for Elena opens with the Details fold expanded. “What
the agent recorded” gives the owner, budget with the owner's quoted words,
ask-first gates, checks and evidence, deadline and cadence, outcome and
constraints. Inferred parts are marked. Proposed gives the agent, recipient and
time. The waiting card offers Elena two equal buttons, Decline… and Approve
(Confirm-first stacked on a phone), with Edit right above them opening the
Edit goal form.

Stories in Storybook

- A goal’s page, proposed
- Another reader
- A goal’s page, proposed, on a phone
- Another reader · phone
- Addressed partner survey proposal
- Addressed partner survey proposal · phone
- Addressed onboarding walkthrough proposal
- Addressed onboarding walkthrough proposal · phone

## A goal's page, reported done

Harbor reports done, and the status gives the checked count. While the
remaining findings are claimed passes with evidence, Waiting on you gives
Elena Review checks & confirm after any request that takes priority.

Stories in Storybook

- A goal’s page, reported done
- Ready to review
- A goal’s page, reported done, on a phone

## A goal's page, ready to confirm

When all checks pass (or only the agent says so), the waiting card shows the
actor, the space subtitle, the question, the check ratio over the check bar,
a toggle summarizing checked vs agent-claimed checks (plus "See details" on a
computer), and two equal buttons: Not yet on the left and Confirm on the right
(on a phone, Confirm on top, Not yet below, and "See details" under them).
After Not yet, the dated reason and Check again open the checks.

Stories in Storybook

- A goal’s page, ready to confirm
- A goal’s page, ready to confirm, on a phone
- After Not yet
- Give a reason

## A standing goal's page

The status chip reads On track (or the current health) with Weekly beside it.
The last eight weeks appear as rounded bars with dates under each on desktop
(and first/last dates on a phone) plus the summary sentence. The Earlier weeks
fold lists the dated rows with their outcomes in words. The Budget fold gives
the current period's burn rate, as in “Spend 90% of this week's pace.”

Stories in Storybook

- Standing goal
- Standing goal on a phone
- Standing goal Details
- Standing goal Details on a phone

## A goal's page, achieved

G-1 after confirmation opens on Checks with final evidence and frozen
pips. Its status records who confirmed it and when. The owner can
reopen it. A dropped goal gives its reason in status.

Stories in Storybook

- A goal’s page, achieved
- Owner
- Dropped

## Drop a goal

The dialog Drop this goal… takes the owner's reason and shows what
dropping does. The reason appears on the goal's row and page.

Stories in Storybook

- Drop a goal
- Drop a goal on a phone
- Drop a goal with open requests
- Drop a goal with open requests on a phone
- Drop a goal with no active work
- Drop a goal with no active work on a phone
- Drop a goal preview failed
- Drop a goal preview failed on a phone
- Drop a goal changed since opened
- Drop a goal changed since opened on a phone

## Offer a goal to a new owner

The dialog Offer to a new owner… opens for the owner or a space lead.
Its picker lists eligible members. The current owner keeps the goal
until the recipient accepts.

Stories in Storybook

- Offer a goal to a new owner
- Offer a goal to a new owner on a phone

## Edit goal

Edit goal opens the goal's saved terms in the same form as New goal.
The existing short name stays until the owner edits it. More settings starts
closed. On a phone, the fields share one full-height screen with Save changes
at the foot.

Stories in Storybook

- Edit goal
- Edit goal on a phone
- Review goal changes
- Review goal changes on a phone
- Edit goal with more settings and check error
- Edit goal with more settings and check error on a phone
- Edit goal stale version notice
- Edit goal stale version notice on a phone
- A proposed goal · Edit on a phone
