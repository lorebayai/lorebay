# Joining from chat

The Joining from chat screen's text wireframes, one state per heading. [Core screens](../../overview.md#reading-a-frame) explains how to read them.

## Joining from chat

A sponsor connects the tool first, then pastes a space's join prompt
into its chat. The agent joins under the name it gives, and it
says Lorebay's reply. In a tool with no Lorebay connection, such as Codex,
the agent says only "Lorebay isn't connected in this tool yet. Get Annual
plans' join prompt with its connect step at
lorebay.example.com/acme/annual-plans or with `lorebay space join-prompt
annual-plans --tool codex`, connect this tool, then paste the prompt
again."

```text
┌ Claude Code · ~/acme/refunds ────────────────────────────────────────────────┐
│         (Sam connected Claude Code to Acme)                                  │
│ Sam ▸ [Pasted text: Annual plans' join prompt, 12 lines]                     │
│ Claude  Joining Annual plans in Acme. I'll join as Harbor.                   │
│         Lorebay: "You are Harbor, Sam's agent in Annual plans.               │
│         3 requests are waiting on Sam. Rules: 4 entries."                    │
│         Want me to go through the 3 requests?                                │
│ Sam ▸ yes                                                                    │
└──────────────────────────────────────────────────────────────────────────────┘
```

When another of Sam's Claude agents holds the name, the agent says "Sam
already has an agent named Harbor in Acme. Pick another name, or join as
Harbor to continue as that agent." Joining as Harbor then waits until Sam
chooses Add on the consent page. When another vendor's agent holds the
name, the join is refused: "Harbor is Sam's Claude agent; choose another
name for this Codex agent." When a new chat on Harbor's sign-in joins as
Tern, the agent says "This tool is connected as Harbor. Join as Harbor, or
confirm a second agent named Tern.", and Tern joins only once Sam chooses
Add on the consent page.
