# Sign in

The Sign in screen's states and their Storybook stories. [Accounts screens](../overview.md) explains the marks they use.

## Sign in

The sign-in page at `lorebay.example.com/sign-in`, which a signed-out
link to a page behind sign-in opens first. It uses the shared cardless 412 px
outside-the-app frame (`surface` edge to edge, centered logo 32 px from the
top, centered title 40 px below, full-width 44 px / 48 px controls, centered
language switcher at the foot). Signing in or switching to
[Sign up](../sign-up/wireframes.md#sign-up-1) keeps the destination. Forgot your password? opens recovery
where the account store offers it. An unconfirmed address sees Confirm your
email first with Send it again. More than two providers fold the rest into a
native disclosure labeled "Other ways to sign in" so every provider stays
reachable without scripts.

When provider buttons are offered, `‹newAccountNotice›` holds an optional
line about creating an account directly above them.

Where the account store checks passwords, the field reads Email and takes an
email alone. A browser whose sign-in ended opens here with “This browser's
sign-in ended. Sign in again.” and keeps the destination. A refusal empties
the password and keeps the rest.

A sign-in asked for again names the step that asked: Sign in again to export,
to delete your account, to change your email, to change your password, to
change two-step sign-in, to create a token, to delete the organization, to
leave the organization or to invite people. For any other step it is titled
Sign in again to do this. It offers only signing in: no Sign up line and no
`‹newAccountNotice›`. Under the button, Go back returns to the page the
person came from, or to code entry from a CLI code, and does nothing else; a sign-in asked for by a download
address has no page to go back to and shows no Go back. Signing in again goes
straight to the step, and the username page waits for the next ordinary
sign-in.

A signed-out export download is titled Sign in to download this export, and
after an ended sign-in the heading is Sign in to Lorebay. After signing in for
a download, the standalone page at `/sign-in/download` stops loading, shows Your
download has started, starts the file download, and offers Go to Lorebay and
Download again.

Stories in Storybook

- Sign in
- Sign in on a phone
- Unconfirmed address
- Sign-in ended
- Sign-in ended on a phone
- Sign-in ended from a link
- Sign-in ended from a link on a phone
- Email and password alone
- Email and password alone on a phone
- Sign in again to do this
- Sign in again to do this on a phone
- Sign in again to export
- Sign in again to export on a phone
- Sign in again to delete your account
- Sign in again to delete your account on a phone
- Sign in to download an export
- Sign in to download an export on a phone
- Export download started
- Export download started on a phone

Each method the server offers draws its own part, and "or" separates two
kinds of entry. A server with one method shows that method alone. Every
provider is a labeled button above the form, and one without a logo shows
its name only. An email link beside a password, and a passkey, are
full-width buttons under Sign in. An email link with no password asks for
Email alone.

- Password only
- Email link only
- One provider only
- One provider only on a phone
- A password and one provider
- A password and one provider on a phone
- Every method
- Every method on a phone
- Six providers
- Six providers on a phone

## Choose your username

The first sign-in asks for a username with the suggested one filled in,
after the server address it completes. A taken name keeps what was typed,
gives the reason and rule under the field, and offers a free suggestion that
fills the field. With no name to suggest, the field is empty and shows a short
prompt; the rule appears only on refusal.

- Username
- Username on a phone
- Username taken
- Username taken on a phone
- No username to suggest
- Saving the username
- Long server address on a phone

## The security check failed

Where the server runs a bot check on password sign-in and it fails, the
page shows “We couldn’t finish the security check.
Your details are kept.” with Try again below the lead. Try again repeats
the check and keeps the typed values. The submit action reads
“Checking…” during the retry. After it passes, the status reads
“Security check ready. Your details are kept.” A press made while the check
runs by itself waits for it, and goes ahead once it passes.

- Security check failed
- Checking
- Security check ready

## Sign in, the second step

Where the account store offers `second_step`, shown after the first step
to a person who has two-step sign-in on, for every way of signing in but a
passkey. The field takes a code as the account store gives it. Continue
runs when the last digit arrives for a six-digit authenticator. The original
destination opens after verification. A held sign-in lock shows when the
person can retry, if a time is available.

Stories: Sign in, the second step · No code typed.

## Set up a new authenticator

A person who signed in with a backup code sets the authenticator app up
again before the destination opens. Use the centered sign-in frame and
the [same setup steps](../sign-in-and-security/wireframes.md#set-up-two-step-sign-in).
Set up a new authenticator explains why the person is here. Back to sign
in replaces Cancel. The scan step opens on entry when the session still
needs setup. With script, a lock before key issuance disables Set up
authenticator until the store’s retry time, when supplied. The code step
shows a lock and restores empty boxes at its deadline. Without script,
the start button submits to the store and stays available for a retry.
When the store allows setup, the page shows the QR code, key, plain field
and native submit.

- Signed in with a backup code
- New authenticator
- New authenticator on a phone
- New authenticator, the key open on a phone
- New authenticator, the key alone
- New authenticator, code entered
- New authenticator, no code typed on a phone
- New authenticator, wrong code
- New authenticator, wrong code on a phone
- New authenticator locked
- New authenticator locked without a time
- New authenticator after its lock expires
- New authenticator without script

## Save your backup codes

The one-time plate has two columns when both fit and one when space is
tight. Copy and Download sit on the last row. I saved them opens the
destination. Without script, the page shows the codes and I saved them.

- New backup codes
- New backup codes on a phone
- New backup codes without script
- Save backup codes without script on a phone at 200 percent text size

## Account deleted

No card: a centered 412px column with the wordmark, 184px seal, 30px title
"Your account is deleted", one sentence ("What you made stays in
{organization}." for one organization, "What you made stays in your
organizations." for several, or none when there are none), and a full-width
48px "Create a new account" link. Another browser that held the sign-in
says "This account was deleted" with "Continue" and no sentence. At the
foot, when at least two languages are offered, a globe menu opens upward
with Automatic first and applies the choice at once with no Save button.

Story: Account deleted.
