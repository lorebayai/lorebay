# CLI code page

The CLI code page screen's text wireframes, one state per heading. [Accounts screens](../overview.md) explains the marks they use.

## Confirm the CLI sign-in

Sam runs `lorebay login` on sam-laptop, and his browser opens the page at
the code's address, drawn without the shell. A browser that isn't signed
in, or signed in longer ago than the server lets `lorebay login` take,
goes through [Sign in](../sign-in/wireframes.md#sign-in-1) first and keeps
the CLI's waiting sign-in; before a username is confirmed, the first
sign-in page comes before the code. The page names the device and the code
the CLI printed, for Sam to match. Confirm signs the CLI in, and Cancel
signs no CLI in.

```text
┌ lorebay.example.com/sign-in/code?code=4KQ-7XM ───────────────────┐
│ Lorebay                                                          │
│                                                                  │
│             Sign in the Lorebay CLI on sam-laptop?               │
│            Check that your terminal shows this code.             │
│                                                                  │
│                            4KQ-7XM                               │
│                        Expires at 14:35                          │
│                                                                  │
│ Signed in as   sam@example.com                                   │
│ Works in       Acme                                              │
│                lorebay.example.com/acme                          │
│                                                                  │
│ [           Cancel            ]  [           Confirm           ] │
└──────────────────────────────────────────────────────────────────┘
```

## Pick the namespace

Where Sam may act in several namespaces, the page asks which one the CLI
sign-in works in, his own org or another he's in, before
Confirm, and binds the sign-in to the one he picks. Where `lorebay login`
named one of Sam's namespaces, its row is already selected. The same rows
work without script.

```text
┌ lorebay.example.com/sign-in/code?code=4KQ-7XM ───────────────────┐
│ Lorebay                                                          │
│                                                                  │
│             Sign in the Lorebay CLI on sam-laptop?               │
│            Check that your terminal shows this code.             │
│                                                                  │
│                            4KQ-7XM                               │
│                        Expires at 14:35                          │
│                                                                  │
│ Works in                                                         │
│ ( ) Acme                                                         │
│     lorebay.example.com/acme                                     │
│ ( ) Sam Ortiz's org                                              │
│     lorebay.example.com/sam                                      │
│                                                                  │
│ [           Cancel            ]  [           Confirm           ] │
└──────────────────────────────────────────────────────────────────┘
```

## Type the code

The CLI on a machine with no browser prints the page's link with its code.
Sam opens the link on his laptop, signs in if the browser isn't, and types
the code. Once it matches a waiting sign-in, the page asks the same
confirmation, naming that machine. The field allows pasting, password
managers and one-time-code autofill.

```text
┌ lorebay.example.com/sign-in/code ────────────────────────────────┐
│ Lorebay                                                          │
│                                                                  │
│ Code                                                             │
│ [ ________ ]                                                     │
│ Your terminal shows it.                                          │
│                                                                  │
│ [                           Continue                           ] │
└──────────────────────────────────────────────────────────────────┘
```

## The code lapsed or doesn't match

A code that matches no waiting sign-in, or that lapsed, is answered under
the field, and the code Sam typed stays in it.

```text
┌ lorebay.example.com/sign-in/code ────────────────────────────────┐
│ Lorebay                                                          │
│                                                                  │
│ Code                                                             │
│ [ 4KQ-7XM  ]                                                     │
│ That code doesn't match a waiting sign-in, or it lapsed. Run     │
│ lorebay login again.                                             │
│                                                                  │
│ [                           Continue                           ] │
└──────────────────────────────────────────────────────────────────┘
```

## The CLI is signed in

Once Sam confirms, the page says the CLI on the device is signed in. A
fresh sign-in the CLI asked for, such as before it creates a token, ends on
"Confirmed. Go back to the Lorebay CLI." instead.

```text
┌ lorebay.example.com/sign-in/code?code=4KQ-7XM ───────────────────┐
│ Lorebay                                                          │
│                                                                  │
│ The Lorebay CLI on sam-laptop is signed in. You can close this.  │
└──────────────────────────────────────────────────────────────────┘
```

```text
┌ lorebay.example.com/sign-in/code?code=4KQ-7XM ───────────────────┐
│ Lorebay                                                          │
│                                                                  │
│ Confirmed. Go back to the Lorebay CLI.                           │
└──────────────────────────────────────────────────────────────────┘
```

## The CLI sign-in was canceled

Cancel ends on "The Lorebay CLI is not signed in", with no action.

Stories in Storybook

- The CLI sign-in was canceled
- The CLI sign-in was canceled on a phone
