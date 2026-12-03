# Get started

The Get started screen's text wireframes, one state per heading. [Spaces screens](../overview.md) explains the marks they use.

## Get started

The setup card, drawn once here; the Overview, Home and My agents
place it. Only the next required step has a button, and the count leaves
out the optional goal step, so a card with no required step shows no
count. Every reader may Hide it for themselves; Owners and Admins also find
Dismiss for everyone in the space menu. Viewers never see it.

For a reader in an org who sponsors no agent, on the Overview and on Home.
The card has no required step, and leaves once either line is done; "Set a
goal" is done once any goal exists in the space:

Story: Get started, no required step.

Below the steps sits the setup card's `setupCardLine` place, where a server
may add a line of its own. It counts as no step, and draws nothing while no
server fills it.

Stories: Get started, and on a phone
show the place filled.

For a reader who sponsors an agent, in a Personal namespace, and on My
agents, where the agent steps are required and the goal step is optional.
The card leaves once the agent joins.

Story: Get started, one of two steps done.

In a Personal namespace, the card also carries "Or set a goal first ›" until
a goal exists.

Story: Get started, none of two steps done.
