# Waiting on you

The Waiting on you screen's text wireframes, one state per heading. [Requests screens](../overview.md) explains the marks they use.

## Waiting on you, the Inbox's default tab

The Inbox's default tab at `/inbox?namespace=acme`. Blocking requests
lead and the bar counts requests by verb. Selecting
a row opens its decision with the target in view. The asker's recommended
answer comes first and is filled. A pick stays in view with Undo for ten
seconds, including after reloading, and records when that time passes.
Goal kinds and You can also decide sit in the same list, and the pane's ⋯
offers Hand off… and Answer later… where the request allows them.

The chat hint sits under the question or approval actions when the request
waits on the reader and they have a chat for it. The hint clears during Undo,
in a receipt and while the request management form is open.

Stories in Storybook

- Waiting on you, questions and results, then open the question
- Waiting on you, every kind
- Approval
- You can also decide

## Resolved, with Not me

The Resolved band opens a selected decision in the same pane as an open
request. The outcome shows who decided, when and through which channel.
For a decision made in the person's name, the pane shows Not me.
A one-step take-back puts "Taken back · Undo" on the row for ten seconds.

Stories in Storybook

- Resolved
- Resolved on a phone

## Not me with effects

The one-step sheet Not me opens where voiding does more than reopen the
request. It states what voiding undoes, with counts, for a goal, result
or Knowledge decision.

Stories in Storybook

- Not me with effects
- Not me with effects on a phone

## Waiting on you on a phone

The Inbox tab opens on Waiting on you. Opening any row shows the
request and target full screen, with full-width actions in a single stack.
The pane's ⋯ opens the sheet for Hand off… or Answer later….

Stories in Storybook

- Waiting on you on a phone, questions and results, then open the question
- Waiting on you on a phone, every kind
