# Emails

The Emails screen's text wireframes, one state per heading. [Notifications screens](../overview.md) explains the marks they use.

## A request email

The email at once for a request, in
[DESIGN.md's email layout](../../../../../DESIGN.md#email): who asks and where,
the question as the large line, one button and no answer buttons. A long
question is cut there at the end of a word; the page shows it whole. An
ownership offer asks “Own <goal>?” there instead of quoting.
The button reads Answer in Lorebay for a request counted "to answer", a question
or a Blocked goal, and Open in Lorebay for any other. Below it stand since when
the asker has waited, in the person's time zone, the answers to choose from and
who passed the request on.

```text
┌ Email ─────────────────────────────────────────────────────────────────┐
│ From: Lorebay                                                          │
│ Subject: Harbor asks: Order #4821 is $640. Refund in full?             │
│ ────────────────────────────────────────────────────────────────────── │
│ Lorebay                                                                │
│ [H] Harbor asks you                                                    │
│     Annual plans · Acme                                                │
│                                                                        │
│ “Order #4821 is $640. Refund in full?”                                 │
│                                                                        │
│ [                          Answer in Lorebay                         ] │
│ Harbor has waited since Dec 4, 10:02 AM Berlin time.                   │
│ Options: Skip this order · Refund in full, or an answer in your own    │
│ words.                                                                 │
└────────────────────────────────────────────────────────────────────────┘
  Sent because this is waiting on you.
  Email settings    Unsubscribe
```

## A security notice

The notice for a new sign-in, for one of the person's agents or for their
browser. It can't be turned off, so it has no settings link. An agent's notice
says what the tool calls itself, and that this can't be confirmed when its mark
isn't verified. Disconnect opens the agent's page with the question ready. A
browser sign-in's Not me opens Sign-in & security, or Forgot password where
`sign_in_security` isn't released, and the email shows no address.

```text
┌ Email ─────────────────────────────────────────────────────────────────┐
│ From: Lorebay                                                          │
│ Subject: Lark signed in from a new tool                                │
│ ────────────────────────────────────────────────────────────────────── │
│ Lorebay                                                                │
│ [L] Your agent in Acme                                                 │
│     Dec 4, 10:02 AM Berlin time                                        │
│                                                                        │
│ Lark signed in from a new tool                                         │
│ It says it is Codex CLI.                                               │
│ We can’t confirm that.                                                 │
│                                                                        │
│ [                           Disconnect Lark                          ] │
│ Did you expect this? Then you are done.                                │
└────────────────────────────────────────────────────────────────────────┘
  We always send this, for your safety.

┌ Email ─────────────────────────────────────────────────────────────────┐
│ From: Lorebay                                                          │
│ Subject: New sign-in on a Mac                                          │
│ ────────────────────────────────────────────────────────────────────── │
│ Lorebay                                                                │
│ Your Lorebay account                                                   │
│                                                                        │
│ New sign-in                                                            │
│ Safari on a Mac                                                        │
│ Dec 4, 10:02 AM Berlin time                                            │
│                                                                        │
│ [                               Not me                               ] │
│ Not you? Secure your account.                                          │
│ Was it you? Then you are done.                                         │
└────────────────────────────────────────────────────────────────────────┘
  We always send this, for your safety.
```
