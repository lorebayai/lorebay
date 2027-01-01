# Sign-in & security

The Sign-in & security screen's states and their Storybook stories. [Accounts screens](../overview.md) explains the marks they use.

## Settings, sign-in and security

The ways to sign in (Password, Google, GitHub without leading icons) and
two-step sign-in (labeled "Two-step sign-in" where the account store offers
`second_step`) share one card, followed by every browser the person is signed
in on in a second card, in a centered 640 px column with 52 px rows (160 px
label, value beside it, borderless primary action at end; filled primary only
for `Set up`). Single cards omit their tray header bar; "Where you’re signed
in" appears above the sessions card. Closed session rows show the short
sign-in day with a separate Details disclosure for the exact timestamp; the
current browser appears first without Sign out. "Sign out everywhere else…" is
a single row inside the sessions card; its confirmation sheet explains that it
ends the other browsers and CLI sign-ins, names how many personal tokens end
when non-zero, and states that agents stay connected (with a link to My
agents). Security emails are noted under Notifications, Always sent. On phones,
the sessions card appears first (unless two-step is required), followed by
Two-step sign-in, Password, Google and GitHub.

On a phone each actionable sign-in, two-step and session row is whole-row
tappable with a trailing chevron, keeping the current browser free of Sign out
and locked reasons visible.

Story: Settings, sign-in and security.


With one way to sign in, here an OIDC provider with no password set, that
way's Unlink gives its place to the line saying why.


## Set up two-step sign-in

Set up opens a centered 460px dialog on a computer and a bottom sheet on a
phone. Put Two-step sign-in above the progress bars and use a separate
heading for each step. At large text sizes the phone scan sheet scrolls as
one, with the actions below the QR and its disclosure. The first two steps
can swipe closed. Closing drops the setup key.
If the store returns a lock before issuing a key, show the retry notice
by Two-step sign-in and disable Set up until a supplied deadline.

**Scan.** Show the QR on a white plate in both themes. Can’t scan it? opens
the grouped key and brings its Copy action into view. On a computer or
wider touch screen, Open it follows the key. A phone leads with Open my app
and offers I’ve added it below. Cancel sits beside the progress label on a
phone. If the store supplies no link, show the key plate under Connect an
authenticator app and use Cancel and Continue. Back from the code step
keeps the same key and brings it into view again if it was open.

**Enter the authenticator code.** Keep the warning about other browsers
above the input. Six digits start checking automatically and Turn on also
submits. Back is unavailable while checking. Use a plain field and the
store’s rule for another format. Put an early press, a wrong code, an
unanswered change or another refusal below the input. A wrong code clears
and refocuses the boxes. During a lock replace the boxes with the viewer’s
retry time, or Try again later, and Close. At the actual deadline restore
empty boxes for the same key. Show the date if the displayed time is on
another day.

Stories: Set up two-step sign-in · Scan with the setup key open · Only a
setup key · Long account name and setup key · Back to an open setup key on
a short phone · Setup key copied on a phone ·
Scan at 200 percent text size · Enter the authenticator code · Checking the
authenticator code · Code above the number keyboard on a short phone ·
Turn on pressed before six digits · Wrong authenticator code · Authenticator
code refused twice · Authenticator code locked · Authenticator code locked
without a time · Authenticator code after its lock expires · No answer from the
account store · Account store refuses the change · Enter a code from a
store with another format · Setup without backup codes.

## Save your backup codes

The one-time receipt shows the codes in two columns when both fit and
one column when space is tight. Copy and Download form the last row of
the plate. I saved them advances to Done. Only this
action closes the receipt. The New codes receipt uses the same plate and
requires successful Copy or Download before acknowledgement.

Stories: Save your backup codes · Save replacement backup codes ·
Save backup codes on a phone at 200 percent text size · Save replacement
codes on a phone at 200 percent text size.

## Two-step sign-in is on

Done states that signing in now takes a code and that other browsers were
signed out. Done closes and refreshes the settings page so it shows the
store’s activation date, remaining backup codes and current browser. A
store without backup codes shows two progress bars during setup and goes
directly from a successful code to Done.

Stories: Two-step sign-in is on · Security settings after setup.
