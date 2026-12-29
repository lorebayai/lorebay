# Sign-in & security

The Sign-in & security screen's states and their Storybook stories. [Accounts screens](../overview.md) explains the marks they use.

## Settings, sign-in and security

The ways to sign in and two-step sign-in (where the account store offers
`second_step`) share one card, followed by every browser the person is signed
in on in a second card, in a centered 640 px column with 52 px rows (160 px
label, value beside it, borderless primary action at end; filled primary only
for `Set up`). Single cards omit their tray header bar; "Where you’re signed
in" appears above the sessions card. Closed session rows show the short
sign-in day with a separate Details disclosure for the exact timestamp; the
current browser appears first without Sign out. Sign out everywhere else ends
the other browsers and CLI sign-ins, naming how many personal tokens end when
non-zero; agents stay connected. On phones, the sessions card appears first
(unless two-step is required).

On a phone each actionable sign-in, two-step and session row is whole-row
tappable with a trailing chevron, keeping the current browser free of Sign out
and locked reasons visible.

Story: Settings, sign-in and security.


With one way to sign in, here an OIDC provider with no password set, that
way's Unlink gives its place to the line saying why.


## Set up two-step sign-in

Where the account store offers `second_step`, Set up opens two-step
sign-in. On a desktop dialog, center the QR code and place the manual setup
key behind a closed “Can’t scan it?” disclosure (leaving the key open in the
key-only fallback), then enter the code the app shows. On a phone, the
authenticator link and key come first, with the QR code available for another
device. The code field is 44px tall with body-large text, and Cancel sits full
width under the main action as a secondary touch-size button. Turn on and view
codes opens the backup codes.

Story: Set up two-step sign-in.


## Save your backup codes

Where the account store offers backup codes with `second_step`, shown
once, after two-step sign-in turns on, and after New codes.
Each code works once in place of a code from the app. Save the codes
manually, with Copy, or with Download. I saved them closes the dialog.

Story: Save your backup codes.
