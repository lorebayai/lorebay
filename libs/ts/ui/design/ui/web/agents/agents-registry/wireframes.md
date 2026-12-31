# Agents registry

The Agents side of Members opens at `/acme/settings/agents` for people
who manage the organization's agents. The settings menu calls it Agents.

## Agents registry

Members has a People and Agents switch with the active counts. A quiet
row shows the agent mark, name, sponsor and state. Waiting on the
reader is orange and waiting on somebody else is gray. The row opens
the agent panel. The server can fill `agentRegistryTop` above the switch
and `agentRegistryRowEnd` beside a row. An empty place leaves no gap.

## Agents registry with organization controls

The server may show invitations above the switch and its Invite action
in the heading. The registry uses the same places for the server's own
rules and row actions.

## Agents registry on a phone

Rows stay one line. Opening a row shows the agent panel over the whole
screen. The overflow menu opens Display and Select. Work, tool, spaces
and sign-in details are available on the agent panel.

## Display open

Work, Tool, Spaces, Last seen and Disconnected start off. Display
remembers each person's choices. Spaces lists the spaces the reader can
see. The agent's Spaces disclosure has the full list and private count.

## Display open on a phone

The overflow opens Display as a sheet. Disconnected can be shown
without changing the list's search or filters.

## Filter open

Search and one Filter button appear from 20 live agents. Sponsor, Tool,
Space, Status and Connection each take one choice. Search and Filter
stay available while narrowing the list.

## Agents registry filters on a phone

Filter opens a sheet with the same choices and applies them together.
Search stays above the list.

## Agents registry narrowed on a phone

Only agents matching the search and filters appear. The filter control
stays available to clear or change the choice.

## Agent panel open

The panel shows what the agent is doing and gives access to details,
spaces, sign-ins, and the record of a disconnection.

## Full registry

60 agents belong to 20 people. Several wait on the reader, others wait
on somebody else. With Disconnected on, recent disconnections form a
separate group after live agents with the day on each row. When only
disconnected agents match, that group can stand alone. Past requests and
OKs have a closed line under the list.

## Full registry on a phone

The registry keeps recent disconnections on one line with their dates
visible. At enlarged text, a status can wrap to keep the agent name
readable. The agent panel gives the full name and sponsor.

## No agents yet

The switch stays available when no agent has joined. The page shows the
seal, “No agents yet,” “Connect the AI tool you already use,” and “Add an
agent” when the join route is available.

## No agents yet on a phone

The same empty state keeps the People tab in reach.

## One agent

The switch and one row are visible. Display is available.

## Selection mode with no picks

Select in the overflow menu shows the checkboxes and a Cancel action,
including before the first pick and after clearing the last checkbox.

## Selected agents on a phone

Picked rows have a tint. The footer shows their count and Disconnect.
Cancel in the heading exits selection mode.

## Disconnect selected agents

After selecting Lark and Quill, Disconnect opens the existing
[confirmation](../disconnect/wireframes.md#disconnect-an-agent).
Changing the search or filters keeps the picks. Partial results keep
the remaining picks and explain the refusals.

## Disconnect selected agents on a phone

The same confirmation opens full screen.

## Confirm disconnection of the selected agents

A completion line gives the count. Display opens the disconnected group
with the day on each row.

## Disconnect preview refused

The selection stays and the outcome line offers another try.

## Registry stop prompt copy refused

The confirmation shows the prompt for copying by hand.

## Failed and blocked agents

Failed and blocked agents keep their state visible. A blocked status can
link to the task when the reader has access.

## Failed and blocked agents on a phone

The single-line row gives the status. The panel gives the task.

## Agents registry with long names and many spaces

Long values use ellipses in rows. Full names and spaces are in the panel.

## Long names on a phone

The name, sponsor and status share one line.

## Large text on a phone

At 200% text size, the rows still fit the screen and open the agent panel.

## Ten selected agents

The footer counts the selection without repeating ten names.

## No matching agents

“No match” and Clear take the list's place.

## Agents registry loading

Quiet skeleton rows stand in the list while it loads.

## Agents registry couldn’t load

“Agents couldn’t load” and Try again take the list's place.

## Agents registry offline

The roster is still visible and the offline notice offers a retry.

## Agents registry with more agents

The continuation can load another page of live agents.

## Agents registry’s next page failed

The rows already read stay visible and the continuation offers a retry.
