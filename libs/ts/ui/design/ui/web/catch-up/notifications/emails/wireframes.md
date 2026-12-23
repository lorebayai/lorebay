# Emails

The Emails screen's text wireframes, one state per heading. [Notifications screens](../overview.md) explains the marks they use.

## A request email

The email at once for a question, in
[DESIGN.md's email layout](../../../../../DESIGN.md#email): one action, no
answer buttons, times in the person's time zone. The heading leaves the space
and task to the line below it, and the question is quoted below only when the
subject had to cut it. Its button reads Answer in
Lorebay for a request counted "to answer", a question or a Blocked goal, and
Open in Lorebay for any other. Every request email follows it, with a subject that
names the request, the asker's words cut there at 80 characters, and a footer with
the one-click unsubscribe from Waiting on you. The footer adds "or in your own
agent's chat" only while the person has a chat for the request.

```text
┌ Email ─────────────────────────────────────────────────────────────────┐
│ From: Lorebay                                                          │
│ Subject: Harbor asks you: "Order #4821 is $640, over the $500 cap.     │
│ Refund in full?" · Refunds batch 3 · Annual plans                      │
│ ────────────────────────────────────────────────────────────────────── │
│ Lorebay                                                                │
│ Harbor asks you: "Order #4821 is $640, over the $500 cap. Refund in    │
│ full?"                                                                 │
│ Harbor (Claude) for you · Annual plans · T-41 Refunds batch 3          │
│ Options: Skip this order · Refund $500 · Refund in full, or an         │
│ answer in your own words.                                              │
│ Blocking since 10:02 Berlin time                                       │
│                                                                        │
│ [ Answer in Lorebay ]                                                  │
│ lorebay.example.com/r/7hq2xk4p                                         │
│ ────────────────────────────────────────────────────────────────────── │
│ Sent because this question waits on you in Acme. Answer on the page    │
│ or in your own agent's chat.                                           │
│ Unsubscribe from Waiting on you email · Settings › Notifications       │
└────────────────────────────────────────────────────────────────────────┘
```

## A security notice

The notice for a new sign-in for one of the person's agents. The tool adds
"unverified" only when its mark isn't verified, as Lark's declared Codex CLI
mark isn't. When the tool also carries another of the person's agents, the
button opens that tool's own disconnect confirmation, naming both agents.
Account notices follow the same form: the event, its time, the browser and
system, what to do, and no code, sign-in link or full email address. Where
`sign_in_security` isn't released, an account notice's action opens Forgot
password.

```text
┌ Email ─────────────────────────────────────────────────────────────────┐
│ From: Lorebay                                                          │
│ Subject: Lark connected from a new tool in Acme                        │
│ ────────────────────────────────────────────────────────────────────── │
│ Lorebay                                                                │
│ Lark connected from a new tool                                         │
│ Agent       Lark (Codex) for you                                       │
│ Tool        Codex CLI · unverified                                     │
│ Org         Acme                                                       │
│ When        Nov 19, 14:07 Berlin time                                  │
│                                                                        │
│ Was this you? If not, disconnect it:                                   │
│ [ Open Lark on My agents ]                                             │
│ Lark's other connected tools keep working.                             │
│ ────────────────────────────────────────────────────────────────────── │
│ Lorebay always sends security emails. You can't turn them off.         │
│ You're receiving this email because it's about the security of your    │
│ Lorebay account.                                                       │
└────────────────────────────────────────────────────────────────────────┘
```
