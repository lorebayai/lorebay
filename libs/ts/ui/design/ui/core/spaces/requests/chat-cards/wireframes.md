# Cards in chat

The Cards in chat screen's text wireframes, one state per heading. [Core screens](../../../overview.md#reading-a-frame) explains how to read them.

These frames show connections allowed to receive the request's words. Core's
Requests doc defines what a shared-channel connection receives and when it can
quote a request.

The person's message comes first. A host that identifies Lorebay puts
its own Lorebay label above the card and the card's byline starts with the
space. Where the host gives no label, the byline starts with Lorebay. The
tile and harness mark are drawn as [initial / harness]. One short agent
line may follow the card in the conversation.

## Card in chat: a question

The options start with none chosen and Send answer is disabled until there
is an answer. Selecting Other… reveals Your answer (required). Submitted
write-ins record the person's exact words.

```text
What's holding up the refunds?

┌────────────────────────────────────────────────────────────────────────────────────┐
│ ⦿ Lorebay · Annual plans · T-41 Refunds batch 3                                    │
│ Order #4821 is $640, over the $500 cap. Refund in full?                            │
│ [H / Claude] Harbor · Question · Blocking · 25 min · R-12                          │
│                                                                                    │
│ Meanwhile: drafting the other 11 refunds                                           │
│                                                                                    │
│ ( ) Skip this order                                                                │
│ ( ) Refund $500                                                                    │
│ ( ) Refund in full                                                                 │
│ ( ) Other…                                                                         │
│                                                                                    │
│ [ Send answer ]  [ Open in Lorebay ]                                               │
└────────────────────────────────────────────────────────────────────────────────────┘

Harbor left #4821 for you.
```

With Other… selected, the options and actions keep their places and the
required field sits between them:

```text
(●) Other…
Your answer (required)
Hold this order until Legal replies.

[ Send answer ]  [ Open in Lorebay ]
```

- Sending: keep the choice or text visible. The primary action reads
  "Sending answer…" and the options, field and both actions are disabled.
- Loading: show the open card's skeleton at its own size. The status
  available to assistive technology is "Loading request".
- Lorebay unreachable: replace the actions with "Can’t reach Lorebay.
  Open R-12 in your browser", linking the last phrase to
  `lorebay.example.com/r/7hq2xk4p`.
- Resolved elsewhere: use the answered card's receipt in place of its
  decision details and actions. It reads "You answered Refund $500 ·
  CLI, sam-laptop · 10:24", "You answered Refund $500 · on the web ·
  10:24" or "Dana answered Refund $500 · on the web · 10:58".
- Words removed: keep the space and target byline without the buoy and
  give only "Question removed · Harbor needs to ask again".
- Read-only: keep the ask and its context without decision controls or the
  buoy, and give the server's sentence. A request the server raises toward
  lifting the hold and a control Approval that can lift it keep their
  actions.
- Long exact words and the longest option labels stay whole. The card
  grows with the content, and the conversation scrolls.

These states also apply to the other kinds. An open navigation-only card
links to the request or step-up page as its kind requires. A resolved card
keeps its byline, headline and caption, drops Blocking and the wait from
the caption, then gives the one receipt line without a separate box.

## Card in chat: a gate approval

The exact values and gate wording come from Lorebay. Ledger's quote is its
claim. An approval with evidence that the person gave it counts as a
step-up.

```text
What needs my approval on vendor payments?

┌────────────────────────────────────────────────────────────────────────────────────┐
│ ⦿ Lorebay · Annual plans · G-3 Vendor payments                                     │
│ $1,240.00 USD to Acme Ltd                                                          │
│ [L / Devin] Ledger · Approval · Blocking · 3 h · R-14                              │
│                                                                                    │
│ Ask before   “Payments over $1,000 need Sam’s approval.”                           │
│ Ledger says: “matches the purchase order”                                          │
│ October invoice INV-2291                                                           │
│                                                                                    │
│ [ Approve $1,240.00 to Acme ]  [ Decline… ]                                        │
└────────────────────────────────────────────────────────────────────────────────────┘

Ledger has October’s paperwork handy.
```

Decline… replaces the two actions with a Reason (optional) field followed
by Decline and Cancel. Sending disables the field and actions and reads
"Sending…". A decline replaces the decision details and actions with
"✓ You declined · on the card in Claude · 10:24", followed by the reason
if given. An approval reads "✓ You approved $1,240.00 to Acme · on the card
in Claude · 10:24". Plain and control Approvals use these same states.

## Card in chat: a control Approval

Lorebay names the exact change and everything it lists before
confirmation. An approval with evidence that the person gave it counts as
a step-up.

```text
Can you make Ana a Viewer in Annual plans?

┌────────────────────────────────────────────────────────────────────────────────────┐
│ ⦿ Lorebay · Annual plans · Space role                                              │
│ Make Ana a Viewer of Annual plans                                                  │
│ [H / Claude] Harbor · Approval · 2 min · R-38                                      │
│                                                                                    │
│ Goals      G-2 loses its agent.                                                    │
│ Tasks      T-38, which Lark started, is canceled. One planned task returns         │
│            to Planned.                                                             │
│ Requests   One request is withdrawn.                                               │
│                                                                                    │
│ [ Approve making Ana a Viewer ]  [ Decline… ]                                      │
└────────────────────────────────────────────────────────────────────────────────────┘

Harbor can help with the handover.
```

## Card in chat: an Approval only the step-up page takes

A space lead's OK for a new agent. A personal token, a webhook, an
unattended run's sign-in and a higher Space role have the same one action
to the step-up page.

```text
Does anyone need an OK to work in Ops?

Lorebay

┌────────────────────────────────────────────────────────────────────────────────────┐
│ ⦿ Ops · Agent access                                                               │
│ Let Echo work in this space                                                        │
│ [E / ChatGPT] Echo for Priya · Approval · 5 min · R-42                             │
│                                                                                    │
│ [ Open the step-up page ]                                                          │
└────────────────────────────────────────────────────────────────────────────────────┘

Echo is ready for the Ops queue.
```

The button opens the request's short link,
`lorebay.example.com/r/6wd2hn9r`, which opens the step-up page.

## Card in chat: a result

Under Tested, each item gives its outcome word with the same mark form.
Review in Lorebay opens the request's link.

```text
Is the vendor FAQ ready to review?

┌────────────────────────────────────────────────────────────────────────────────────┐
│ ⦿ Lorebay · Annual plans · T-67 Vendor FAQ                                         │
│ FAQ drafted: 14 answers                                                            │
│ [H / Claude] Harbor · Result · result v2 · 1 d · R-15                              │
│                                                                                    │
│ Tested                                                                             │
│ ◦ Claimed pass · Every link opens                                                  │
│ ◦ Not run · Reads clearly to a vendor                                              │
│ ◦ Checked · Vendor names match the plan                                            │
│ Confidence: medium; pricing not rechecked                                          │
│                                                                                    │
│ [ Review in Lorebay ]                                                              │
└────────────────────────────────────────────────────────────────────────────────────┘

Harbor can walk through the FAQ edits.
```

## Card in chat: a goal proposal

Terms follow their order of authority, with the person's words quoted and
each inferred term marked. The headline and deadline give the outcome.
Each check's proof sits behind the request link.

```text
Turn my refund notes into a goal.

┌────────────────────────────────────────────────────────────────────────────────────┐
│ ⦿ Lorebay · Annual plans · G-7                                                     │
│ Clear the refund backlog                                                           │
│ [J / Claude] Juno · Proposal · 2 h · R-20                                          │
│                                                                                    │
│ Owner        Sam                                                                   │
│ Budget       “keep it under $200”                                                  │
│ Ask before   Refunds over $500 need Sam’s approval inferred                        │
│ Checks       Under 20 refunds open                                                 │
│              Median refund under 48 h inferred                                     │
│ Deadline     “by Dec 1”                                                            │
│ Cadence      Weekly                                                                │
│                                                                                    │
│ [ Open in Lorebay ]                                                                │
└────────────────────────────────────────────────────────────────────────────────────┘

Juno can revise the terms.
```

## Card in chat: a plain approval

A plain Approval's action names the values. When it is under a goal that
has no gate for the action, it also gives the goal's label "G-3 · Ask
before: not listed".

```text
Is the Acme invoice ready?

┌────────────────────────────────────────────────────────────────────────────────────┐
│ ⦿ Lorebay · Annual plans · T-38 Acme invoice                                       │
│ $1,240.00 USD to Acme Ltd                                                          │
│ [L / Devin] Ledger · Approval · 2 h · R-13                                         │
│                                                                                    │
│ Ledger says: “Pay Acme for October?”                                               │
│ Invoice INV-2291                                                                   │
│                                                                                    │
│ [ Approve $1,240.00 to Acme ]  [ Decline… ]                                        │
└────────────────────────────────────────────────────────────────────────────────────┘

Ledger has the purchase order handy.
```

## Card in chat: a knowledge proposal

The card gives the change's summary and a row that names the action: "New
entry", "1 change" or "N changes", or "Removal". The request link opens
the difference and decision.

```text
What's ready for Knowledge review?

┌────────────────────────────────────────────────────────────────────────────────────┐
│ ⦿ Lorebay · Annual plans · Refund policy                                           │
│ Merge the two refund guides into one                                               │
│ [Q / Codex] Quill · Proposal · 3 h · R-23                                          │
│                                                                                    │
│ 2 changes                                                                          │
│                                                                                    │
│ [ Open in Lorebay ]                                                                │
└────────────────────────────────────────────────────────────────────────────────────┘

Quill can update the links next.
```

## Card in chat: a Rule change

A Rule change uses the Knowledge proposal's form and opens the step-up
page.

```text
What's the proposed Rule change?

┌────────────────────────────────────────────────────────────────────────────────────┐
│ ⦿ Lorebay · Annual plans · Refund Rule                                             │
│ Require a policy link in each FAQ answer about limits                              │
│ [Q / Codex] Quill · Proposal · 25 min · R-24                                       │
│                                                                                    │
│ 1 change · Changes a Rule                                                          │
│                                                                                    │
│ [ Open the step-up page ]                                                          │
└────────────────────────────────────────────────────────────────────────────────────┘

Quill used the refunds report.
```

## Card in chat: an achievement

When the host fits the full confirmation context and all checks pass
independently, the card can take confirmation. Each check gives its
evidence and source, including a flag beside an independent pass that also
has a claimed pass. The same context gives what confirming does and the
final spend. When the host fits a preview but lacks room for those facts,
its one action reads Open in Lorebay and opens the request's focused
confirmation.

```text
Is the launch plan done?

┌────────────────────────────────────────────────────────────────────────────────────┐
│ ⦿ Lorebay · Annual plans · G-1                                                     │
│ Launch plan                                                                        │
│ [Q / Codex] Quill · Achievement · 1 h · R-31                                       │
│                                                                                    │
│ ◦ Passed · C-1 Checkout load time · 118 ms in the launch report · Dana             │
│ ◦ Passed · C-2 The launch email is ready to send · Approved draft · Ana            │
│ ◦ Passed · C-3 Legal signs off the launch email · Sign-off note · Priya            │
│                                                                                    │
│ Confirming    Takes Quill off G-1 · cancels 2 planned tasks · tells                │
│               2 working tasks’ agents                                              │
│ Final spend   $84 of $200                                                          │
│                                                                                    │
│ [ Confirm achievement ]                                                            │
└────────────────────────────────────────────────────────────────────────────────────┘

Quill has the launch materials.
```

```text
Is the launch plan done?

┌────────────────────────────────────────────────────────────────────────────────────┐
│ ⦿ Lorebay · Annual plans · G-1                                                     │
│ Launch plan                                                                        │
│ [Q / Codex] Quill · Achievement · 1 h · R-31                                       │
│                                                                                    │
│ [ Open in Lorebay ]                                                                │
└────────────────────────────────────────────────────────────────────────────────────┘

Quill has the launch materials.
```

The preview links to `lorebay.example.com/r/5ck8vn3t`.

## Card in chat: an achievement with a claimed pass

While a check has only a claimed pass, the one action opens the step-up
page. Where the card fits the full context, it gives the checks with
evidence and source, the impact and final spend. The step-up page lets the
owner pass each claimed check before confirming.

```text
Is the launch plan done?

┌────────────────────────────────────────────────────────────────────────────────────┐
│ ⦿ Lorebay · Annual plans · G-1                                                     │
│ Launch plan                                                                        │
│ [Q / Codex] Quill · Achievement · 2 h · R-30                                       │
│                                                                                    │
│ ◦ Passed · C-1 Checkout load time · 118 ms in the launch report · Dana             │
│ ◦ Passed · C-2 The launch email is ready to send · Approved draft · Ana            │
│ ◦ Claimed pass · C-3 Legal signs off the launch email · Sign-off note · Quill      │
│                                                                                    │
│ Confirming    Takes Quill off G-1 · cancels 2 planned tasks · tells                │
│               2 working tasks’ agents                                              │
│ Final spend   $84 of $200                                                          │
│                                                                                    │
│ [ Open the step-up page ]                                                          │
└────────────────────────────────────────────────────────────────────────────────────┘

Quill can show you the handoff.
```

## Card in chat: ownership

Accept ownership records the decision. Open in Lorebay opens the request's
link.

```text
Who owns Partner onboarding?

┌────────────────────────────────────────────────────────────────────────────────────┐
│ ⦿ Lorebay · Annual plans · G-4                                                     │
│ Partner onboarding                                                                 │
│ (S) Sam · Ownership · 12 min · R-21                                                │
│                                                                                    │
│ Sam asks you to own G-4 Partner onboarding.                                        │
│                                                                                    │
│ [ Accept ownership ]  [ Open in Lorebay ]                                          │
└────────────────────────────────────────────────────────────────────────────────────┘

Juno can share the handover.
```

(S) = Sam.

## Card in chat: a blocked goal

The answer is text or a link. Send answer stays disabled until the field
has an answer.

```text
What's blocking the interview round?

┌────────────────────────────────────────────────────────────────────────────────────┐
│ ⦿ Lorebay · Ops · G-2                                                              │
│ Customer interview round                                                           │
│ [L / Claude] Lark · Blocked goal · Blocking · 4 h · R-22                           │
│                                                                                    │
│ Which dispatch teams can we contact first? List only teams that agreed.            │
│                                                                                    │
│ Answer or link (required)                                                          │
│ ________________________________________                                           │
│                                                                                    │
│ [ Send answer ]  [ Open in Lorebay ]                                               │
└────────────────────────────────────────────────────────────────────────────────────┘

Lark has the interview guide ready.
```

## Card in chat: a product request

The kind's own labels, Blocking rule, fields and decisions come from the
server's own feature. In this example the feature allows an answer on the
card. A decision taken only on the step-up page or a web uses the card of
[an Approval only the step-up page takes](#card-in-chat-an-approval-only-the-step-up-page-takes).

```text
What's waiting in the dispatch planner?

┌────────────────────────────────────────────────────────────────────────────────────┐
│ ⦿ Lorebay · Ops                                                                    │
│ Which delivery window works for East depot?                                        │
│ [L / Devin] Ledger · Dispatch review · Blocking · 8 min · R-55                     │
│                                                                                    │
│ The driver needs it before leaving.                                                │
│                                                                                    │
│ ( ) Morning                                                                        │
│ ( ) Afternoon                                                                      │
│ ( ) Other…                                                                         │
│                                                                                    │
│ [ Send answer ]  [ Open in Lorebay ]                                               │
└────────────────────────────────────────────────────────────────────────────────────┘

Ledger can notify the driver.
```

## Card in chat: a question answered here

The unboxed receipt replaces the options, meanwhile line and actions.
The open byline's buoy and caption's Blocking and wait go with them.
A written answer appears in the receipt in quotes.

```text
What's holding up the refunds?

┌────────────────────────────────────────────────────────────────────────────────────┐
│ Lorebay · Annual plans · T-41 Refunds batch 3                                      │
│ Order #4821 is $640, over the $500 cap. Refund in full?                            │
│ [H / Claude] Harbor · Question · R-12                                              │
│                                                                                    │
│ ✓ You answered Refund $500 · on the card in Claude · 10:24                         │
└────────────────────────────────────────────────────────────────────────────────────┘
```

## Card in chat: a connection without tap evidence

Where the host can show a card but the connection cannot give evidence
that the person made a decision, the read-only preview offers only Open
in Lorebay. The link opens the request or the step-up page as the decision
requires. This applies to Approvals as well as answers.

```text
What's holding up the refunds?

┌────────────────────────────────────────────────────────────────────────────────────┐
│ ⦿ Lorebay · Annual plans · T-41 Refunds batch 3                                    │
│ Order #4821 is $640, over the $500 cap. Refund in full?                            │
│ [H / Claude] Harbor · Question · Blocking · 25 min · R-12                          │
│                                                                                    │
│ Meanwhile: drafting the other 11 refunds                                           │
│                                                                                    │
│ Decide in Lorebay from this connection.                                            │
│                                                                                    │
│ [ Open in Lorebay ]                                                                │
└────────────────────────────────────────────────────────────────────────────────────┘

Harbor left #4821 for you.
```

## Card in chat: a limited host

A host that cannot show a card with the decision context gives the full
text and the link in the chat. The goal proposal includes the proof for
each check in the text.

```text
Turn my refund notes into a goal.

Lorebay · Annual plans · G-7 Clear the refund backlog

Owner        Sam
Budget       “keep it under $200”
Ask before   Refunds over $500 need Sam’s approval inferred
Checks       Under 20 refunds open · the refunds queue count
             Median refund under 48 h inferred · the weekly refunds report
Deadline     “by Dec 1”
Cadence      Weekly

Juno · Proposal · 2 h · R-20

Open in Lorebay: lorebay.example.com/r/4w8xg2kd
```
