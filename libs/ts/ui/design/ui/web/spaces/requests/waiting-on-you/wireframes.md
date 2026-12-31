# Waiting on you

The Waiting on you screen's text wireframes, one state per heading. [Requests screens](../overview.md) explains the marks they use.

## Waiting on you, the Inbox's default tab

The Inbox's default tab at `/inbox?namespace=acme`. Title, tabs, and `Display`
sit on one line on a computer (`Display` is in `⋯` on a phone and always shows
while something waits). Requests holding up work lead, and only the tab counts
what waits. A Display menu holds filters, the order (`default`, `oldest`,
`space`, `kind`), and show switches (`Name of the space`, `Kind of request`,
`Age`) saved per organization and person. Selecting a row opens its decision
card with a top line (`1 of 9`, Previous, Next, `⋯`), then a single 520px
column with one left edge: 44px tile with tool corner mark beside
`<agent> asks` and the space, the question (26px, 22px over 80 characters),
closed `See details` (holding kind, Holding up work, task key/name,
provenance, `ifNoAnswer`, and `meanwhile`), and the answers. Up to four
supplied answers show at once, with any supplied recommendation first and
filled using the agent's short name; more expand in place under "Show N more
answers", and "Write another answer" opens the editor with Cancel and Send.
Number keys 1–4 are opt-in and follow the reader's `single_key_shortcuts`
setting on every page. After answering, a green band shows the choice, "You
answered", and Undo for ten seconds (pinned beside long labels), followed by
full-width "Next". On a phone, the top bar shows back arrow, `1 of 9`, and
`⋯`; the question sits in the middle; the foot pins the recommended answer,
"More answers" (bottom sheet with "Write another answer" at foot), and "See
details". Goal kinds and You can also decide sit in the same list, and `⋯`
offers Hand off… and Answer later… where the request allows them. A question
asked with no task or goal shows its space alone, with no target link, and its
row names its asker. An Approval to erase an entry links the entry by its key
and path beside its space.

When the kind of an Approval says nothing is left to change, the person who
decides it reads that sentence above the actions.

When an open request moved from another waiter, one quiet inline notice under
the question says who it moved from or by and why (marking former members).

Plain approvals and goal decisions share the same 520px waiting card (640px on
their own page): asker tile and asks line (`<agent> asks for your approval`,
`<agent> says this goal is reached`), the question kept visible at the top, one
quiet `surface-sunken` block for the agent's name/value pairs (label at start,
value at end, wrapping when long) or goal checks with their source and evidence
links, the consequence line while open and decidable (`After you approve,
<agent> can go ahead. Lorebay itself does nothing.` when the server confirms it
does not act itself), closed `See details` below what is decided (sheet on a
phone), and two equal buttons (`Decline` and `Approve`, or `Not yet` and
`Confirm`) side by side on a computer with main last and stacked main-first on
a phone. Long approval text keeps `"Show the rest"` inside a card and
`"Read the rest"` on a full page until the end is shown, while `Decline` stays
enabled.

The empty heading reads `Nothing is waiting on you in <name>.` with the
current namespace's name, centered with a 112px seal, one line, and one button
(tabs stay, Display hides). An open request for an agent to join that the
reader can't answer ends with `Waiting on <person>.`, and the empty heading
beside it reads the same.

Stories in Storybook

- Waiting on you, questions and results, then open the question
- Waiting on you, every kind
- Question · no target
- Question on a finished task
- Question on a finished task · phone
- Approval
- Approval · nothing left to change
- You can also decide

## Question on a finished task

A question asked on a task that finished Done stays in Other requests, marked
"Task finished" on the row and in the pane header. It no longer blocks the
task. The person can answer it as usual or dismiss it with one tap via Dismiss.

Stories in Storybook

- Question on a finished task
- Question on a finished task · phone

## The full review in the pane

Selecting a review or a goal proposal shows everything it asks the reader to
accept, above its actions.

- A result gives its headline, then Deliverables, Decisions, Tested, Reviewer
  notes, Next step, Confidence and Related tasks. Each list is a row that says
  how much it holds, and Tested also says how many checks failed. On a computer
  Tested starts open and the other lists start closed; on a phone they all
  start closed. A part with nothing in it says “None stated” and doesn't open.
  Each tested item names who checked it, then what the task's agent says, with
  the agent's evidence. A failed item says who reported the failure, with their
  note and evidence, before the agent's.
- A Knowledge change shows what it does and where, the text, summary and
  other changes in one band, then why. A new entry also shows its summary and reads as plain
  text, a change marks what it removes and adds and folds its unchanged parts,
  and a Rule change is shown whole. Details, closed at first, holds the key and
  path, the version the change was written for, similar entries or “None
  stated”, and the preview as approved. A difference too large to show gives
  its size, the most one read shows, the new text and, open under it, the
  version in force. On the Rule approval sheet, an eligible Rule change uses
  the question title, who follows it, the full text in one quiet filled area
  (stacked Now and New blocks when changed), the attributed reason, and closed
  See details.
- A Rule change the reader can't decide still shows its why and its text, and
  says who decides it, with no decision. Whoever wrote it can take it back.
  A Viewer reads any other change the same way.
- One Knowledge change doesn't repeat the title, asker or why the pane
  already gives; its band names what it does and where. Several each fold
  under their title, with their own actions.
  A long change keeps its actions in reach: at the foot of the pane, or of the
  screen on a phone.
- A goal's terms are all in view. The owner's words are quoted with their
  author, and each part an agent inferred has a dotted underline and the tag
  “inferred”. A goal without a budget says “No budget”.
- A change to a goal gives the agent's rationale, then each term before and
  after, then the goal's health and checks after approval. Changed words keep
  their author and their “inferred” tag inside the marked text.

Stories in Storybook, under Full review

- A long Rule change
- Your own Rule change
- Someone else’s Rule change
- Several Knowledge changes
- A goal’s terms
- A goal change
- A result with little stated

## Confirm achieved in the Inbox

Confirm achieved opens over the pane. It lists every check with its state,
who set it and the evidence, then what confirming changes and the reported
spend. A refused confirmation stays open and says why just above the buttons.
A goal with claims nobody has checked says how many are left and continues on
the approval page.

Stories in Storybook, under Full review

- Confirm achieved with many checks
- Confirm achieved, refused

## Resolved, with Not me

The Resolved band opens a selected decision in the same pane as an open
request. It offers the "Recorded by agents" filter beside the Resolved header,
including when nothing was resolved today. The outcome shows who decided, when
and through which channel. For a decision made in the person's name, the pane
shows Not me. On a computer, a one-step take-back puts "Taken back · Undo" on
the row for ten seconds; on a phone it sits in the opened record.

In a batch, each decided change shows its own channel. Where an agent relayed
a reply, the quote and any **Not me** or **Undo** action sit with that change.
This also applies while another change is waiting. A taken-back change names
who took it back. An opened record keeps long replies in full.

With no matching relayed decisions, the band shows "Nothing was recorded in
your name in <name>." (with Clear filter when a filter is set).

On a phone, each row uses the same compact single-line layout as Waiting
(32px tile with tool mark, truncated title, wait once over a day, chevron) with
no Undo button, while keeping the full asker name in its accessible label and
showing Display-selected facts on a compact second line.

Stories in Storybook

- Resolved
- Resolved on a phone
- A pending batch with a relayed approval
- A pending batch with a relayed approval on a phone
- A resolved batch with decisions made in chat
- A resolved batch with decisions made in chat on a phone
- Recorded by agents
- Recorded by agents on a phone
- Recorded by agents · empty
- Recorded by agents · empty on a phone

## Not me with effects

The one-step sheet Not me opens where voiding does more than reopen the
request. It states what voiding undoes, with counts, for a goal, result
or Knowledge decision.

Stories in Storybook

- Not me with effects
- Not me with effects on a phone

## New for you

The tab opens with New for you: the finished results the reader hasn't
opened, newest first, each task once, in the All tab's row form. The heading
says how many there are. It shows the newest three on a computer with a quiet
"Show all N" link, and the newest two on a phone with a quiet "N more" link,
opening the rest in place until the page is loaded again. A row opens its task and
leaves once opened. A result whose review waits on the reader stays with what
waits instead. With nothing new there is no heading. With the rest open, Load
more finished tasks, under the rows, adds the next page while there is one.
Mark as read on a row reads every result of its task.

Stories in Storybook

- New for you
- New for you on a phone
- New for you with 30 results
- New for you with 30 results on a phone
- New for you, then show all

## Connect your AI

Where Home isn't released, a person with nothing to decide and no tool signed
in gets the Connect your AI card in place of the empty heading. In the
Inbox it shows with no filter set, nothing waiting and nothing resolved today, to
someone who may write in a space or create one. Where Home is released, the card
stands on Home instead, for a person
[in no space](../../../catch-up/catch-up/home/wireframes.md#in-no-space-yet) and
for one
[with a space and no tool](../../../catch-up/catch-up/home/wireframes.md#with-a-space-and-no-tool). A banner the server shows
above the Inbox, such as an invitation, stands above the card, and the card's
main button is secondary while it shows. The Inbox omits the empty heading
under the banner and shows the card or next step if either applies.
In an organization the card's title names the organization. A server may put
one line under the card, in its `inboxEmpty` place.

The card offers Claude, Claude Code and Codex, with Cursor, Copilot CLI,
Antigravity (with Google's one-color mark) and Another tool under More. More
stays open once the person opens it to pick a tool. A choice
opens that tool's [connect steps](../../../agents/join-prompt/wireframes.md)
over the page. On a phone the card says setup is easiest on a computer.
More tools holds the copyable page address in the empty Inbox. When the
card is embedded with other content, the address stands beside the hint.
It shows no `https://` and holds no ID.

The card reads the connection again when the page is focused and when the
steps close. With a tool signed in and no agent in a space it says the next
step: go back to Claude Code or Antigravity and say what you want to work on
(with nothing to paste), paste the message again in a new Codex chat, or paste
the prompt into any other tool. Under every
connected line, a quiet row holds Connect another tool, which shows the tool
choice in place, and for Claude Code also Copy the message again. While Lorebay hasn't heard
from Claude Code's or Codex's plugin, the card then holds the
[suggestion to add it](../../../agents/join-prompt/wireframes.md). Once an agent
works in a space, the line below the empty heading names the agent and space.
With several, it says where their questions show. What follows a connection shows
whenever nothing waits and no filter is set, above the resolved requests; only
a request resolved today keeps the card itself away.

Stories in Storybook

- Connect your AI
- Connect your AI on a phone
- Connect your AI in an organization
- Connect your AI in an organization on a phone
- Claude Code steps
- Claude Code steps on a phone
- Codex steps
- Codex steps on a phone
- Antigravity steps
- Antigravity steps on a phone
- Claude steps
- Claude steps on a phone
- Another tool’s steps
- Another tool’s steps on a phone
- Claude Code connected
- Claude Code connected on a phone
- Codex connected
- Codex connected on a phone
- Antigravity connected
- Antigravity connected on a phone
- Another tool connected
- Another tool connected on a phone
- Connect your AI with an invitation waiting
- Connect your AI with an invitation waiting on a phone
- Codex connected with an invitation waiting
- Codex connected with an invitation waiting on a phone
- Invitation waiting with no card
- Invitation waiting with no card on a phone
- One agent at work
- One agent at work on a phone
- Several agents at work
- Several agents at work on a phone

## Waiting on you on a phone

The Inbox tab opens on Waiting on you. Opening any row shows the
request and target full screen, with full-width actions in a single stack.
The pane's ⋯ opens the sheet for Hand off… or Answer later….

Stories in Storybook

- Waiting on you on a phone, questions and results, then open the question
- Waiting on you on a phone, every kind
- Question · no target · phone
- Approval · nothing left to change · phone

## Request result changes form, agent gone

The changes form shows the disconnected-agent sentence above the reason field. The closed `Tag (optional)` row opens the tag selector. The action is `Ask for changes`.

## Request result changes form, agent gone on a phone

The same sentence stays with the reason field on the phone form. `Ask for changes` is the main action.

## Batch decline stops partway through

One warning in the request pane counts recorded declines, names any changes already approved, and distinguishes an unconfirmed decline from the changes left waiting because they were never sent. The failed send can be retried on its own.

## Standalone request page · Knowledge batch revised while declining

The confirmation names every revised change and keeps the typed reason. Show the new version closes the confirmation and scrolls to the first revised change, placing focus on its heading control.
