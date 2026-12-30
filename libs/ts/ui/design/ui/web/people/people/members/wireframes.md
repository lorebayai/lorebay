# Members

The Members screen's states and their Storybook stories. [People screens](../overview.md) explains the marks they use.

## Members

Rowanfield's Members page, seen by its admin Jordan Ellis. Each row gives
the person's face, name and role, and up to three tiles of the sponsored
agents the reader may see, with the count of any more. A robot tile and
an agent count stand in for identities the reader cannot see. Alex Novak is Admin
and Elena Ortiz is Member. The opened record gives the join date and
sponsored agents. Role changes and removal start in that record on a
computer. Former members' records show when they left or were removed.

The settings navigation holds Members, the audit log, Agents, Export (for
people who may export the organization) and each section a server adds, as the
reader's access permits. A server's own
fills sit at the head of Members (`membersHeader`), at each row's end
(`memberRowEnd`) and below the list (`membersFooter`). Where a server
fills none of them, nothing shows there. While a footer's own filter
shows only its rows, the list is hidden and the rows stand alone under
the heading.

Stories in Storybook

- Members
- Members on a phone
- Member details
- Member details on a phone
- Former member
- Former member on a phone
- Former members shown
- Former members shown on a phone
- A member with many agents
- A member with many agents on a phone

"Current and former" adds former members to the list, each with when they
left or were removed. On a phone, the role and former members sit inside
Filters, beside the search.

## The head of Members

The head of Members, `membersHeader`, where a server's fill sits, above
the list and outside its counts. With no fill, the list starts at the
head.

## Remove a member

Jordan opens Priya Shah's record and chooses Remove. The 460px dialog (bottom
sheet below 600px) asks "Remove Priya Nair?" with short lead sentences:
the server's access line (or losing access now), which agents stop / how many
tasks are canceled, and any pending requests that are withdrawn or left
unassigned. Below that sits the shared "Passes on" list: newly-read
private spaces first (lock icon, "can read it now" only for gaining Owners of
that space), other spaces, goals with their space in gray, at most one open
requests row showing its actual recipient(s), and hidden items ("You" for
the viewer, "to an Owner" for spaces and goals, "to someone else" for requests).
Rows that grant new private-space access (named or "1 private space | You")
always show. A quiet "Show N more" button aligned with the list's start edge
reveals remaining "Passes on" rows and a second "Also ends" list (planned tasks
returned, goals losing their agent, tokens, CLI sign-ins, webhooks — label at
start, count at end) and moves focus
to the first newly revealed row. On a phone below 600px, rows stay one line
when both parts fit; only pairs that don't fit wrap the person onto a second
line, and numbers never wrap. Any server line stays in sight on every width.
With access alone, there are no lists and no expand button. Giving Priya a
server's own role that caps her Space roles at Viewer keeps her read access and
uses the existing question sheet with its "See what changes" disclosure.
Lifting that role says her higher Space roles apply again and keeps the
restored spaces behind "See what changes".

Storybook: Remove a member · Remove a member with no work · Give a role that caps Space roles · Lift a role that caps Space roles · Lift a role that caps Space roles on a phone.

Phone confirmation states: Remove a member · Remove a member with no work · Give a role that caps Space roles.

Storybook: Remove a member with many effects.

## A server's own role

A server can offer its own roles after Admin and Member, in the role picker
and the role filter. When it stops offering one, a person who holds it keeps
its name in the list and the record (shown as plain text where the reader
cannot change it), and nobody else can be given it.

Storybook: A server's role in the role picker · A server's role that's no
longer offered · A server's role that's no longer offered on a phone ·
Members filtered by a server's role · Members filtered by a server's role on
a phone.

## A change and its answer

A role change keeps its answer beside the role: on its way, saved, refused
in the server's own words, or unanswered. A removal keeps its answer in the
confirmation, which stays open until the server replies. After a change
with no answer, the role and Remove both stay locked while the record is
open. After a removal, the record stays open as a former member's.

A role change that needs a fresh sign-in waits in the tab (bound to the
viewer, namespace, member, role, current role, preview and idempotency key)
and sends the browser to Sign in with `resume=<key>` in `next`. On return it
goes on once with the same key. For a server's own role, it checks the list
again first; if the list changed, the confirmation reopens with a warning
above the buttons and waits for a new confirmation. If the account,
namespace, member or role changed, or the change is no longer available, it
stops and shows a notice above the list.

Storybook: A role change on its way · A role change saved · A role change
refused · A role change with no answer · A role change whose preview changed
after sign-in · A role change whose preview changed after sign-in on a
phone · A removal being checked · A removal that couldn't be checked · A
removal refused · A removal with no answer.

## Members that load or fail

The title and the filters stay while the list loads or fails. An opened
record loads and fails inside its own panel, with its Back in place.

Storybook: Loading · Members can't load · Members can't load on a phone · A
record loading · A record loading on a phone · A record can't load · A
record can't load on a phone.

## Org settings on a phone

Rowanfield's settings index offers Members, the audit log, Agents and
each section a server adds, as the reader's access permits. Back in the
Members header opens the index. On a phone the index lists the sections
in the computer's order, and each opens full screen with Back. An opened record fills the screen, keeps the desktop fact labels and has its
own Back, with the role as a touch button and Remove at the foot of the record.
The role picker fills the screen, while role change and removal confirmations
open as bottom sheets with stacked actions at the foot (main action on top)
and "See what changes" opening a second "What changes" view with Back. A
server's fill at the head of Members keeps its place on a phone.
Decisions for the org stay in the Inbox.

Storybook: Org settings on a phone · Member details on a phone · Role
picker on a phone · Role change on a phone · Remove a member on a phone.
