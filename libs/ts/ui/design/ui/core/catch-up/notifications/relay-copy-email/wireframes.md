# Relay copy email

The Relay copy email screen's text wireframes, one state per heading. [Core screens](../../../overview.md#reading-a-frame) explains how to read them.

The copy covers decisions recorded for the person, sent on the server's
relay-copy schedule, in
[DESIGN.md's email layout](../../../../../DESIGN.md#email). Not me opens the
Inbox's Recorded by agents view with the take-back question ready; the press in
the email decides nothing. An answer that can't be taken back has no Not me.
The copy can't be turned off, so it has no settings or unsubscribe link.

## The relay copy email

The large line is the count. Each row gives the answer in quotes when it is
words, then what it was about. With one agent, its square stands beside the
first line.

```text
┌ Email ─────────────────────────────────────────────────────────────────┐
│ From: Lorebay                                                          │
│ Subject: Juno recorded 2 answers for you                               │
│ ────────────────────────────────────────────────────────────────────── │
│ Lorebay                                                                │
│ [J] Juno recorded these for you                                        │
│     Acme · Dec 4, 10:24 AM to 10:26 AM Berlin time                     │
│                                                                        │
│ 2 answers                                                              │
│                                                                        │
│ “Refund $500”                                              [ Not me ]  │
│ Refunds batch 3                                                        │
│ ────────────────────────────────────────────────────────────────────── │
│ “Skip it”                                                  [ Not me ]  │
│ Refunds batch 4                                                        │
│                                                                        │
│ Not you? Undo it in Lorebay.                                           │
│ Was it you? Then you are done.                                         │
└────────────────────────────────────────────────────────────────────────┘
  We always send this, for your safety.
```

## The relay copy email for one decision

The recorded answer is the large line. Below it stand what it was about, the
person's own words as a quote and where they said them. The quote is left out
when it only repeats the answer.

```text
┌ Email ─────────────────────────────────────────────────────────────────┐
│ From: Lorebay                                                          │
│ Subject: Juno recorded “Approved” for you                              │
│ ────────────────────────────────────────────────────────────────────── │
│ Lorebay                                                                │
│ [J] Juno recorded this for you                                         │
│     Acme · Dec 4, 10:24 AM Berlin time                                 │
│                                                                        │
│ Approved                                                               │
│ Your decision on Refunds batch 3                                       │
│                                                                        │
│ “Looks right, send it.”                                                │
│ You, in Claude                                                         │
│                                                                        │
│ [                               Not me                               ] │
│ Not you? Undo it in Lorebay.                                           │
│ Was it you? Then you are done.                                         │
└────────────────────────────────────────────────────────────────────────┘
  We always send this, for your safety.
```

## The relay copy email for a goal offer

A goal offer still waiting says who is asked, then shows the goal's name, which
opens it, and its checks. A goal with no checks shows only its name.

```text
┌ Email ─────────────────────────────────────────────────────────────────┐
│ From: Lorebay                                                          │
│ Subject: You offered Priya the goal “Partner onboarding”               │
│ ────────────────────────────────────────────────────────────────────── │
│ Lorebay                                                                │
│ [J] Juno recorded this for you                                         │
│     Acme · Dec 4, 10:24 AM Berlin time                                 │
│                                                                        │
│ You offered Priya a goal                                               │
│ Priya is being asked, and you lead it for now.                         │
│ ────────────────────────────────────────────────────────────────────── │
│ Partner onboarding                                        3 of 6 checks│
│ ██████████████████████████████████░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░ │
│                                                                        │
│ [                               Not me                               ] │
│ Not you? Undo it in Lorebay.                                           │
│ Was it you? Then you are done.                                         │
└────────────────────────────────────────────────────────────────────────┘
  We always send this, for your safety.
```
