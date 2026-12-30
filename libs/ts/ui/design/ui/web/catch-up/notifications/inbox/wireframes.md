# Inbox

The Inbox screen's text wireframes, one state per heading. [Notifications screens](../overview.md) explains the marks they use.

## Inbox, the All tab

Title, tabs (`Waiting on you`, `All`), and `Display` sit in one horizontal line
on a computer. All lists updates and requests beside the selected record in a
392px list and reading pane split. Compact 56px rows show a 32px actor tile
with tool corner mark, 1-line truncated title, muted actor, and trailing wait
once over a day (`2 days`, not `2 d`); the selected row uses `primary-subtle`
with radius 10. Request rows in All use the same compact row form, keeping All's
fixed unread-dot gutter, normal weight when read, resolved outcome, error line,
and Undo. The shared 280px Display menu holds filters that open in place, Sort (`default`, `oldest` on
All; `default`, `oldest`, `space`, `kind` on Waiting), Show (`Name of
the space`, `Kind of request`, `Age`) saved per organization and person, Unread
only and Mark all as read on All, and Reset. Show uses checkmarks on a computer and switches in the phone sheet. It is always shown while something
waits. On a phone it opens as a sheet from `⋯`; New for you shows two rows then
a quiet `N more` line. Resolved omits its daily total when 0. A filled
`inboxBanner` slot sits above the tabs and counts nowhere. The kind filter's
choices hold its `notificationGroups` place, where a server may name its own
kinds in the label of the choice they file under, adding no choice.

Stories in Storybook

- The All tab

## Phone, the Inbox's All tab

All sits under the phone header, with Display in a sheet opened from `⋯`
(holding filters, order, show switches, Unread only, and Mark all as read).
Every group uses the same single-line phone row (32px tile with tool mark,
1-line title, a decided goal request's outcome, wait once over a day, chevron).
Each row opens its record full screen.

Stories in Storybook

- The All tab on a phone
- Filters on a phone

## Filters with long names and many values

Inside Display, each filter uses a select whose menu scrolls and shows each
name whole. Choosing another value replaces the first. Reset clears filters,
order, and show switches. On a phone, `⋯` opens the Display sheet with the same
controls and Done at the foot.

Stories in Storybook

- A long filter label and many values
- A long filter label and many values · phone

## More of a list

All ends with Older, then "End of list." Waiting on you ends with Load more
requests, and drops it once every request is listed. While a page loads, the
button says so. A page that fails leaves the list as it is, with Try again
and what failed under it.

Stories in Storybook

- More requests
- More requests didn’t load
- All · the end

## Changes without an answer

One block above the tabs lists each change the server didn't answer for:
the record, what the person tried and its own Try again. A change on the
open record shows in its pane instead.

Stories in Storybook

- One write got no answer
- Several writes got no answer

## Taking a decision back

Not me opens a dialog, or a sheet on a phone, that lists what taking the
decision back undoes, or only asks when nothing else changes. It offers
Cancel and Take it back. When the list changes in between, the dialog stays
open with the new list and says so.

Stories in Storybook

- Take back a decision with many effects
- Take back a decision with one effect
- Take back a decision with nothing to undo

## Your agent's product request

Sam's own agent, Harbor (Claude Code), asks Sam for a decision of a kind a
product registers with its server. The row reads the kind's verb, the product's
label for the kind, and Harbor with the request's target. The pane holds the
one decision block that the step-up page also shows: the target, what Harbor
wants, Harbor's byline with the request key, each item the request names once
when there are two or more, and the facts the product gives for its kind. Below
the facts sits its `inboxPaneDetails` place, where a server may add facts about
the request. Each action is a decision the product registers, under its label,
and Approve names the count; one item shows only in the heading and the
action's accessible name. "Decline…" asks "Why decline?" with an optional
reason that Harbor gets. The outcome takes the place of the actions in the
pane. On a phone the facts scroll above a full-width action stack pinned at the
foot, Approve first.

## Your agent's product request that makes something

Harbor asks for a decision that makes something of the product's, such as
a space with its join prompt. The row reads the product's label and Harbor
with the namespace it asks in. The block shows the facts the product gives
for the kind. Approving opens what the decision made, where the product
names it.

## Your agent's product request on hold

The product holds the decision back: a danger notice in the block gives
the product's sentence for why. Approve is unavailable; "Decline…" stays.

## Your agent's product request refused

The product refuses an approval when Sam gives it: the block gives the
product's sentence for the refusal, such as a limit and "Try again later.",
with "This request is still open." Nothing is recorded, the row still
waits, and the actions stay.

## Your agent's product request declined

"Declined by Sam", the product's line for what didn't happen, such as
"Nothing sent" or "Nothing created", and "Harbor told" replace the
actions. The row moves to Resolved.

## Your agent's product request withdrawn

A request the product withdrew, such as after Sam lost the right to
decide it, reads "Withdrawn", the cause the product names, and "Harbor
was told." It offers no action.

## Your agent's product request already decided

The outcome replaces the actions: who decided, where and when, such as
"Approved by Sam in Lorebay · 10:42 AM", after the product's line for what
the decision did.

## Your agent's product request you can't decide here

The pane keeps the decision block and puts one line in place of
the actions: "Can’t be answered while Acme is read-only" while Acme is
read-only, "Reconnect to decide this request." offline, or "You can read
this request." when Sam can only read it.

## Your agent's product request answered elsewhere

When Sam answers on the step-up page while the Inbox shows the
request, "Sam approved on the step-up page at 10:40 AM" with Next request
takes the place of the actions.

## Your agent's product decision not recorded

"Your approval wasn’t recorded. Approve again." sits above the
actions until Sam decides again.

## Your agent's grouped product requests

Harbor's requests can share one grouped row, as other requests
do. Opening one puts Back to grouped requests above its decision block,
and deciding returns to the group.

## The request address no longer applies

An address for a stale request opens the Inbox with a notice above the list. The reader picks a request to open its pane.
