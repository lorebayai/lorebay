# From a coding tool

The From a coding tool screen's text wireframes, one state per heading. [Requests screens](../overview.md) explains the marks they use. The tool's own form is [A form in a coding tool](../../../../core/spaces/requests/coding-tool-form/wireframes.md#a-form-in-a-coding-tool-1).

## A gate approval on the step-up page

Signed-in readers see the approval step-up page inside the app frame, with
`< Inbox` (arrow-only on a phone) and the overflow menu in the top bar. The
compact header shows the agent square with its corner tool mark, who asks, and
the space name without request keys or age. The question is the heading, the
single currency amount stands large without a box, remaining facts use
left-aligned hairline rows, the rule wording shows as `"You said: …"` without a
key, and the non-acting consequence line stays visible while actionable.
`"See details"` unfolds in place at every width to hold Meanwhile, request key,
age, target link, opener, and notified rows.

When a password is required, it replaces supporting details below the header,
title, lead amount, and rule line, keeping the `"Forgot it?"` link, optional
`"Use Google instead"` link, optional frequency note, and single-line wrong
password error directly beneath the field. Buttons keep one height across
every step. Settled states show the outcome heading (`"You approved this
payment"`, `"You declined this payment"`, `"{name} approved this payment"`, or
`"{name} took this request back"`), a hairline outcome row with time (or centered date line when
answered elsewhere), and a single `"Next request"` or `"Back to Inbox"` button.

Stories in Storybook

- Gate approval
- Gate approval on a phone
- Gate approval details open
- Gate approval details open on a phone
- Password step
- Password step on a phone
- Wrong password
- Wrong password on a phone
- Declining
- Declining on a phone
- Approved receipt
- Approved receipt on a phone
- Approved receipt without next request
- Declined receipt
- Declined receipt on a phone
- Already answered elsewhere
- Already answered elsewhere on a phone
- Withdrawn
- Read only
- Loading
- Refresh failed
- Approval without an amount
- Long names and many facts
- Long names and many facts on a phone
- Control approval
- Control approval on a phone
- Spaceless control approval

## Your agent's request declined

The product's outcome, such as "Declined by Sam · Nothing changed · Harbor
told", replaces the actions.

Stories in Storybook

- Product requests
- Product requests on a phone

## Your agent's request withdrawn

A request the product withdraws after Sam lost the right to decide it
reads "Withdrawn", with the cause the product names and "Harbor was
told.", and offers no action.

Stories in Storybook

- Product request
- Product request on a phone

## Your agent's request already decided

The product's outcome, such as "Dispatch scheduled · Approved by Sam in
Lorebay · 10:42 AM" or "3 dispatches scheduled", replaces the actions.

Stories in Storybook

- Product request
- Product request on a phone
- 3 product requests
- 3 product requests on a phone

## Your agent's request decided on the step-up page

When the step-up page records Sam's decision, its receipt,
"Dispatch scheduled" and "by Sam on the step-up page · 10:42 AM", takes the
place of the actions.

Stories in Storybook

- Decided
- Decided on a phone

## Your agent's request offline

"Reconnect to decide on this request." with Try again sits
above the card, and both actions stay unavailable until Lorebay
reconnects.

Stories in Storybook

- Offline
- Offline on a phone

## Your agent's request read only

When Sam can only read the request, "This request is
read-only." takes the place of the actions.

Stories in Storybook

- Read only
- Read only on a phone

## Rule step-up: one change

When `step_up` and `short_links` are released and a request read carries
`step_up`, `/r/<token>` renders the request on one 560px sheet: who asks
for your approval and the space, a question title for the act ("Add this
Rule?", "Change this Rule?", "Remove this Rule?", "Stop following this as a
Rule?", "Make this a Rule?"), one sentence saying who follows it, the full
Rule text in one quiet filled area (or stacked "Now" and "New" blocks for a
changed Rule, with unchanged bodies still shown in full), the asker's
attributed reason, closed "See details" (About, Folder, server effects,
Asked, Request, opener, key, path, placement, similar, preview), and
equal-width Decline and Approve buttons. Approve sends on the first press.
On a phone, "Why, and details" opens a bottom sheet with Back.

Stories in Storybook

- One Change
- One Change Phone

## Rule step-up: password step

Opened in the same sheet after the server asks for a password: "Approve
with your password", the password field, Back, and Approve. The full Rule
text and read marker remain mounted above the form.

Stories in Storybook

- Password Step
- Password Step Phone

## Rule step-up: wrong password

The server refused the password: its sentence and "Nothing was sent. This
request is still open." sit above the cleared password field and actions.

Stories in Storybook

- Wrong Password
- Wrong Password Phone

## Rule step-up: locked

Too many wrong passwords: one sentence states when the person can try again
in local time above the password field and actions.

Stories in Storybook

- Locked
- Locked Phone

## Rule step-up: two changes

Two pending Rule changes in one request share the sheet, divided by a line,
each in a labeled group naming its question and Rule name with its own
evidence and equal-width Decline and Approve buttons.

Stories in Storybook

- Two Changes
- Two Changes Phone

## Rule step-up: one decided of two

One Rule change shows its receipt with no channel words while the second
change stays open and decidable.

Stories in Storybook

- One Decided Of Two

## Rule step-up: receipt

A resolved Rule change showing its receipt ("by Sam on the step-up page ·
10:42" when resolved with a channel; no "by" line when unnamed, stale, or
withdrawn).

Stories in Storybook

- Receipt
- Receipt Phone

## Rule step-up: revised

A change revised since the page opened shows the server's sentence above
its closed confirmation and updated evidence.

Stories in Storybook

- Revised

## Rule step-up: out of date

A change written for an earlier entry version warns that it cannot be
approved while keeping Decline available.

Stories in Storybook

- Out Of Date

## Rule step-up: read only

A pending Rule change the reader may not decide shows its evidence and
"This request is read-only."

Stories in Storybook

- Read Only

## Rule step-up: no longer a Rule

A change whose entry stopped being a Rule while the page was open keeps its
title and one line saying it isn’t decided on this page, with no evidence and
no actions.

Stories in Storybook

- No Longer A Rule
- No Longer A Rule Phone

## Rule step-up: recorded, not refreshed

A decision was recorded, but the page couldn’t read the request again. The
warning notice asks the reader to reload and takes focus; open cards hide
their actions without claiming the request is read-only.

Stories in Storybook

- Refresh Failed
- Refresh Failed Phone

## Rule step-up: card refresh failed

Where a decision was refused or an expired retry could not reread the request,
the affected change keeps its controls disabled and shows a warning notice with
a Reload action. The notice takes focus when it appears so the next Tab reaches
Reload.

Stories in Storybook

- Card Refresh Failed
- Card Refresh Failed Phone

## Rule step-up: signed in again, nothing recorded

A person without a password signs in again to approve. Where that clearly
records nothing, one danger alert above the changes says why and takes focus:
the sign-in was left, took too long before anything was sent, was someone
else's, or couldn't be shown to be new. The changes keep their actions, so
they can still be declined.

Stories in Storybook

- Sign In Cannot Approve
- Sign In Cannot Approve Phone
- Sign In Other Account
- Sign In Other Account Phone
- Sign In Unfinished
- Sign In Unfinished Phone
- Sign In Too Long
- Sign In Too Long Phone

## Rule step-up: signed in again, check request

Where the browser already sent the approval and cannot confirm its outcome, or
the held entry is missing, one warning alert above the changes asks the person
to check the request instead of claiming nothing was recorded.

Stories in Storybook

- Sign In Check Request
- Sign In Check Request Phone
- Sign In Check Request Expired
- Sign In Check Request Expired Phone
- Sign In Other Account Sent
- Sign In Other Account Sent Phone
- Sign In Missing
- Sign In Missing Phone

## Rule step-up: offline

A notice says to reconnect, and both actions stay unavailable.

Stories in Storybook

- Blocked

## Rule step-up: long text

A long name, claim and new text wrap on the sheet, with nothing cut and
nothing to scroll sideways.

Stories in Storybook

- Long Text
- Long Text Phone

## Rule step-up: signed in as an account without access

Where the person comes back signed in as an account that cannot open the
request, the shared outside-the-app unknown-address page shows its normal title
with one sentence in its lead slot and reveals nothing about the request. See
[Decision link as another account](../../../shell/not-found/wireframes.md#decision-link-as-another-account).

## Goal step-up: review checks & confirm

The goal's owner reviews the sheet under “Confirm {goal}?”. The effects are in
the band, then the checks with their evidence and any spend. Only a claimed
check has a Pass box. Confirm achieved stays disabled until each is ticked; the
number left sits above the actions. Not yet… and Confirm achieved share the
width. The asker, opener and who hears use the Rule step-up's sheet.

Stories in Storybook, under Goal step-up

- Review checks & confirm
- Review checks & confirm on a phone

## Goal step-up: password step

After Confirm achieved asks for a password, retain the checked boxes above the
password field and offer Confirm achieved and Back. The field takes focus.
Wrong password and locked use the Rule step-up notices. Signing in again and
recorded-but-not-refreshed use the Rule step-up shell, saying “confirmation”.

Stories in Storybook, under Goal step-up

- Password step
- Password step on a phone

## Goal step-up: wrong password

The server's sentence sits above the cleared password field and the actions.

Stories in Storybook, under Goal step-up

- Wrong password

## Goal step-up: revised checks

Show the current checks and evidence and clear all Pass boxes when the reviewed
revision changes. The refusal takes focus. If a goal no longer needs step-up,
continue to its request.

Stories in Storybook, under Goal step-up

- Revised checks

## Goal step-up: Not yet takes a reason

The required “What remains?” form replaces the actions. Keep goal open records
the reason without asking for a password; Back returns to the checks.

Stories in Storybook, under Goal step-up

- Not yet takes a reason

## Goal step-up: confirmed receipt

A receipt replaces the checks and actions, naming the person, the channel and
the time. A Not yet receipt also gives the reason the goal remains open.

Stories in Storybook, under Goal step-up

- Confirmed receipt

## Goal step-up: Not yet receipt

The receipt names the person, the channel, the time and the reason the goal
remains open.

Stories in Storybook, under Goal step-up

- Not yet receipt

## Goal step-up: stale

A request whose checks no longer pass shows “No longer applies” and no decision
controls. Withdrawn and the sign-in notices use the Rule step-up states.

Stories in Storybook, under Goal step-up

- Stale

## Goal step-up: goal link

Where Achievement requests are off and step-up and short links are released,
the owner of a waiting finite goal sees “Is {goal} reached?” at its short
link. The asker, check count and consequences of confirming appear above two
equal actions. See details opens checks and evidence in place, even without
other effects or reported spend. For up to eight checks the count opens
those details on phones and closes them on computers once open. With more
checks, groups below the count show who checked them or which proof they used.
While details are open, the owner's name appears and the evidence replaces
the summary. Other effects and reported spend appear with the limit and stop
guidance. Cancellation stays visible in both states and during password entry.

Claimed passes open as one question per check, with its evidence. Yes, ready
moves to the next check or the goal. Back returns to the previous check.
The passes are recorded with the goal only when the owner confirms. If
confirmation asks for a password, the field replaces See details and the
count can still open check evidence. While evidence is open it scrolls
behind the pinned password field and its two actions.
Returning from fresh sign-in restores the reviewed checks and leaves Confirm
for the owner to press. Not yet opens “What is missing?” and sends the owner's
reason without recording passes.

The short link stays in the address bar for refusals and receipts. If a check
loses its pass and the decision closes, the page names the goal and explains
why. A confirmed receipt names the reached goal and the time. It identifies
the agent who led the goal if the decision page showed that agent. A Not yet receipt leads with
the owner's words and the date, and identifies any agent still working on it.
See goal opens the goal page where released.

Stories in Storybook, under Goal step-up

- Goal link
- Goal link on a phone
- Goal link with many checks
- Goal link with one check
- Goal link claimed checks
- Goal link claimed check with a file
- Goal link password
- Goal link wrong password
- Goal link Not yet
- Goal link confirmed receipt
- Goal link Not yet receipt
- Goal link revised checks
- Goal link long names

## Goal decision step-up: proposed goal

The goal's owner reviews a proposed goal's terms in authority order with quoted
words and inferred marks kept apart. Proposal versions from v2 onward appear
under the title. Approve submits directly without a step-up prompt; Decline
opens an optional reason form. Opener and who hears stay visible before
submission.

Stories in Storybook, under Goal decision step-up

- Proposed goal
- Proposed goal on a phone

## Goal decision step-up: proposed change

Shows the server's field-by-field differences, tags, effects and health preview
inside the band, with the agent's rationale labeled as its claim outside the
band. A change that does not reword a check approves directly without a step-up
prompt.

Stories in Storybook, under Goal decision step-up

- Proposed change without step-up

## Goal decision step-up: reworded check step-up

A change that rewords a check asks for the owner's password before approving.
Wrong password keeps the request open and clears the field.

Stories in Storybook, under Goal decision step-up

- Reworded check password step
- Reworded check password step on a phone
- Reworded check wrong password

## Goal decision step-up: proposed drop

Shows the drop summary and what approving does (who leaves the goal and how
many planned tasks cancel) before Approve or Decline.

Stories in Storybook, under Goal decision step-up

- Proposed drop

## Goal decision step-up: reversing change

Shows the server's take-back note in place of a proposer and rationale, hides
the asker prefix, notifies nobody, and offers Dismiss (no reason form) with a
Dismissed receipt.

Stories in Storybook, under Goal decision step-up

- Reversing change
- Dismissed receipt

## Goal decision step-up: read-only, stale and receipts

When decision permission is lost while open, the terms or change stay visible
under a read-only notice with no decision controls. Stale requests show the
server's reason with no decision controls. Receipts show the server's channel
words.

Stories in Storybook, under Goal decision step-up

- Read-only
- Stale with reason
- Approved receipt from coding tool
- Approved receipt from command line
- Approved receipt on the web
- Goal dropped receipt
- Edited approval receipt
- Edit proof mismatch refusal

## Goal decision step-up: editing before approving

When editing a pending goal proposal or proposed change, `Edit, then approve`
sits as a quiet link below the two-button `Approve` and `Decline` footer.
Editing opens a compact single-column edit form with core fields visible first
and secondary/unchanged sections (`Constraints`, `Budget`, `Checks`,
`Ask-first gates`) folded behind disclosures with counts; `Review edits` asks
the server for the resulting difference, effects, terms, title, and health
preview, and `Approve with your edits` stays unavailable until the exact
current draft has been reviewed. When edits are carried from off-page, a notice
explains that they are pending and offers `Discard edits`, which restores the
live unedited proposal without changing it.

Stories in Storybook, under Goal decision step-up

- Carried edit with step-up
- Carried edit clears step-up
- Editing proposed change
- Editing proposed change on a phone
- Editing checks and gates open
- Editing validation error
- Edits discarded
- Reviewed edit clears step-up
- Reviewed edit requires step-up
- Reviewed proposed goal edit
- Editing proposed goal

## Request result changes, agent gone

The decision page shows the disconnected-agent sentence above the written reason. The closed `Tag (optional)` row opens the tag selector. `Ask for changes` submits the review.

## Request result changes, agent gone on a phone

The same sentence stays with the written reason above `Ask for changes`.
