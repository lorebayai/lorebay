# My agents

The My agents screen's text wireframes, one state per heading. [Agents screens](../overview.md) explains the marks they use.

## My agents

Centered 880px column at `/agents`. The title row holds `My agents` (28px
Fraunces), `Display` (`listKind: "my-agents"`, facts `Space`, `Tool`,
`Last seen`, `Disconnected`, all off by default), `Add an agent` (bordered
secondary while a waiting or failed card shows, primary otherwise; opens the
join sheet), and `⋯` (`Disconnect all in {namespace}…`).

At most two attention cards stand above the list, waiting questions first and
then failed tasks; extra items collapse to a quiet row (`"{count} more waiting
on you"` when all remaining wait on you, or `"{count} more"` when mixed).
- Waiting question card: 32px mark with 16px corner tool logo, `"{agent} asks"`,
  space name, 20px Fraunces question, recommended option as filled primary
  button (one press submits with the 10-second Undo receipt in place) plus
  `More answers` opening the full question dialog (or `Answer` / `Review` when
  no preset option is recommended or the request is an approval/step-up).
- Failed task card: red dot, linked `"{task} failed"` title (opening clears
  Failed on the server), agent name (age omitted unless the timestamp belongs
  to that failed task), failure reason, and `Copy prompt` opening the copy
  sheet titled `"Paste this into {tool}"`.

Below the attention cards, quiet 50px rows sit in one raised card (32px mark
with 16px corner tool logo, medium name, muted inline current work, optional
Display facts, single 7px dot and state word, chevron). Each row keeps the
agent’s real server state even while a prior failed-task card sits above.
Fewer than six agents sort A to Z without search, filter, or Sort controls.
From six agents (or while narrowed), search and one `Filter` menu button sit
above the list, with status counts inside the menu (no chip strip). Refusal
lines (`agentRefusalEnd`) and `PluginHint` sit directly under their row.
Disconnected agents from the last 30 days sit below the list when Display
`Disconnected` is on (or when zero live agents remain).

While a live Claude Code or Codex sign-in of yours hasn’t run the plugin,
its agent’s row says “Suggested: add the plugin”. It opens the
[join control’s block](../join-prompt/wireframes.md#copy-the-join-prompt),
with “Added it already? Start a new chat.”

Where track record is released, it adds "7 of 9 first time" to the
agent’s Details section. The band holds Agent spend (M) and Connected tools
(S), and adds Returned and failed (M) where released. Its start is the
`myAgentsBand` slot.

Stories in Storybook

- My agents
- My agents on a phone
- Large text on a phone
- Roster
- Waiting on you
- Answered with Undo
- Recently disconnected
- Plugin suggested
- Plugin suggested on a phone
- Failed and blocked agents
- Failed and blocked agents on a phone

## Agents in other tenants

My agents shows the number of agents you sponsor in each other
namespace above the current roster. In Rowanfield, “1 more agent in Elena
Ortiz's org ›” opens My agents in Elena's own org. There, “5 more agents
in Rowanfield ›” opens the Rowanfield roster. Each link keeps the
destination in the words. A namespace with zero agents has no line.

Stories in Storybook

- From an organization
- From an organization on a phone
- From a personal namespace
- From a personal namespace on a phone
- No agents in other tenants
- No agents in other tenants on a phone

## My agents with no agents yet

When no agents exist and a tool can connect (without an already-connected
tool waiting on its next step or an open space to join), a centered sheet
shows `"Which AI do you use?"`, `"It joins {namespace} as your agent."`, the
app's tool list (`HarnessLogo` beside each tool name, two columns on a
computer, stacked rows on a phone; `"Another tool"` full width without an
icon), and `"Or create a space yourself"` below. Selecting a tool opens the
full-page connect flow with that tool chosen. Spend, connected tools, and
returned-and-failed cards are hidden while zero agents exist; `myAgentsBand`
still renders when supplied by the server. Viewers and personal namespaces
without space creation keep `"No agents yet"` with `"Your agents can only read
in {namespace}."` or `"Your agent can join once you have a space."`.

## My agents with one agent

When one live agent exists with no filters, search, or disconnected history
shown, My agents shows a centered 640px card with the agent's mark, name link
to its page, and status dot. While the agent has an active task, `"Doing now"`
stands above the Fraunces task title (never its key), muted space name, equal
`"Copy prompt"` and `"Open task"` buttons, and `"Finished"` below listing the
server-returned finished tasks with relative dates. When the agent has no
active task, no failure, and no finished tasks, it shows `"Just joined"` (or
`"Idle · no space yet"` when it has no space yet),
`"Ask: “What should I work on next?”"` with primary `"Copy"` (`"Add an agent"`
demotes to secondary), and `"Then try"` with two rows, each with `"Copy"`.
When idle with finished tasks, it says `"Nothing doing right now."` and shows
only `"Finished"`. Waiting and failed attention cards stay visible above.

Stories in Storybook

- No agents yet
- No agents yet on a phone
- First agent joined
- No agents yet in a personal namespace
- No agents yet in a personal namespace · phone

## My agents in an empty account

A person in no space of an org that has one to join reads "Browse
Rowanfield’s spaces" where the new space link would be, and never "Create
your first space".

A person in no space gets the
[Connect your AI](../../spaces/requests/waiting-on-you/wireframes.md#connect-your-ai)
card, with "or create a space yourself" under it, which opens the new space form. Where
there is no card to offer, "Your agent can join once you have a space."
appears under "Create your first space" for a person who may create spaces,
with "Create a space" opening the new space form. Where the server offers
`org_join_prompt`, the primary action is "Set up with your agent" and the new
space link reads "or create a space yourself". The primary action opens
[Copy the join prompt](../join-prompt/wireframes.md#copy-the-join-prompt)
titled "Set up with your agent", whose join prompt names the account and no
space. A person who may not create spaces sees "No agents yet" with "Your
agent can join once you have a space."

Once the agent joins, its row shows with "no space yet", until it creates the
first space, which then shows here and on Home at once.

Stories in Storybook

- Empty account
- Empty account on a phone
- Connect your AI
- Connect your AI on a phone
- A space to join
- A space to join on a phone

## My agents on a phone

Full-page phone header `← My agents [⋯]`; `⋯` holds `Display`, `Add an agent`,
and `Disconnect all in {namespace}…`. Waiting question card sits on top with
stacked buttons (recommended option primary, `More answers` below). Failed
tasks collapse to one quiet card row (`● {count} task failed`) opening a sheet
listing each failed task with linked title, reason, and `Copy prompt`. Below,
flat 56px rows show mark, name, single dot and state word, and chevron with no
inline work line or buttons.

Stories in Storybook

- Agent list and waiting on a phone
- The agent list on a phone
- Agent details on a phone
- Agent details from the served page
- Agent details from the served page on a phone
- Agent details with one sign-in
- Agent details with one sign-in on a phone
- My agents on a phone
- Roster on a phone
- Waiting on you on a phone
