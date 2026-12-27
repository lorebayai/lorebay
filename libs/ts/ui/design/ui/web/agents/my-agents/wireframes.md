# My agents

The My agents screen's text wireframes, one state per heading. [Agents screens](../overview.md) explains the marks they use.

## My agents

Lark’s question about the launch note leads the roster at
`/agents`. Each row starts with the agent’s tile, tool mark and name.
The line below carries its current activity or waiting question. Today’s
shared writes sit at the right on one scale, and spend appears in the
opened record. The header menu holds Disconnect all in Rowanfield.

Opening Lark’s question keeps the task name on the row and shows the
exact question with the Inbox answers below it. A preset answer stays
held for 10 seconds with Undo. The disconnected group shows Briar and
the action Bring Briar back, which opens
[Copy the join prompt](../join-prompt/wireframes.md#copy-the-join-prompt).

While a live Claude Code or Codex sign-in of yours hasn’t run the plugin,
its agent’s row says “Suggested: add the plugin”. It opens the
[join control’s block](../join-prompt/wireframes.md#copy-the-join-prompt),
with “Added it already? Start a new chat.” (For Codex it adds that if Codex
keeps Lorebay’s sign-in outside a file or the macOS Keychain, the suggestion
stays because Lorebay hasn’t heard from the plugin.)

An opened record gives each of your live sign-ins “· Receives Personal
context” or “· No Personal context” after when it was used. It also gives
each live sign-in the note “If where the tool posts changes, disconnect
it and connect it again.” beside its Disconnect control when one is
shown. When the agent has one sign-in, the note sits beside “Disconnect
{name}…”. Ended sign-ins carry neither.

Where track record is released, it adds "7 of 9 first time" to the
opened record and a Track record section before its controls, including
on a phone. The band holds Agent spend (M) and Connected tools (S), and
adds Returned and failed (M) where it is released, with your agents as
their subject. The band's start is its `myAgentsBand` place, where a server
may add a widget about your agents. A row whose agent a server's own limit
refuses gives the server's limit line and ends in its `agentRefusalEnd`
place, where the server may add a way to ask past it.

From six agents, the roster adds group headings, the count strip, filters,
sort and search. The default order is by what needs the reader’s attention,
then A to Z within each group. On a phone, the count sits under the title at
full width; each row shows its agent, one line and status without meta,
sponsor or activity, and opens either its request (with Agent details) or
its agent page.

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

The setup card, as [Get started](../../spaces/spaces/get-started/wireframes.md#get-started-1) draws
it, leads, with steps 1 and 2 required here and the goal step optional.
When the first agent joins, its row shows below the heading and the card
leaves, its required steps done. While a
request waits on the reader and no row here holds it, the line "3 waiting
on you · Open" sits directly above the card. Each widget is a dashed
figure until its first record. The card's place is its `myAgentsSetupLine`
place, where a server's own line takes the card's place.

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

The Me tab, in the desktop’s order.
The chevron opens the agent. Each row’s chevron and ⋯ menu are 44×44 and
sit side by side without overlapping. The dock opens either the join
sheet or the waiting decision pane, with answers pinned at the foot. The
list ends in the workspace footer, so its last card scrolls fully above
the Review dock. An opened record keeps the same Personal context label
and reconnect note on a phone.

From six agents, chips in words, such as "1 to answer", "1 failed" and "4
working", sit above the rows, with the group headings.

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
