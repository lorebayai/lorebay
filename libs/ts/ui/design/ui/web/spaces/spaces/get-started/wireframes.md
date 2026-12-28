# Get started

The Get started screen's text wireframes, one state per heading. [Spaces screens](../overview.md) explains the marks they use.

## Get started

The setup card, drawn once here; the Overview, Home and My agents
place it. Only the next required step has a button, and the count leaves
out the optional goal step, so a card with no required step shows no
count. Every reader may Hide it for themselves; Owners and Admins also find
Dismiss for everyone in the space menu. Viewers never see it.

On the Overview, Hide stands at the right end of the header. The card goes
once the server has answered, and “Get started is hidden.” offers Undo for
ten seconds; a refusal leaves the card and says why. Connect your tool opens
its steps over the page, in a dialog or on a phone a sheet. They stay open
when the card goes, and “Harbor joined Ops.” says when the reader's agent
arrives. A goal step shows only where goals can be set.

Dismiss for everyone takes the card from every reader's Overview once the
server has answered, and “Get started is gone for everyone in Ops.” offers
Undo for ten seconds. Undo brings it back for everyone who hadn't hidden it.

For a reader in an org who sponsors no agent, on the Overview and on Home.
The card has no required step, and leaves once either line is done; "Set a
goal" is done once any goal exists in the space. On the Overview, Bring your
own agent is one row that opens both steps in place. On a computer the closed
row shows “Connect your tool · Paste the join prompt” beside or under the
label. After a tool connects, step 1 is checked and the note reads “Paste
the join prompt”.

Story: Get started, no required step.

Below the steps sits the setup card's `setupCardLine` place, where a server
may add a line of its own. It counts as no step, and draws nothing while no
server fills it.

Stories: Get started, and on a phone
show the place filled.

For a reader who sponsors an agent, in a Personal namespace, and on My
agents, where the agent steps are required and the goal step is optional.
The card leaves once the agent joins. On the Overview a computer shows the
steps side by side, and a phone only the next one.

Story: Get started, one of two steps done.

In a Personal namespace, the card also carries "Or set a goal first ›" until
a goal exists.

Story: Get started, none of two steps done.
