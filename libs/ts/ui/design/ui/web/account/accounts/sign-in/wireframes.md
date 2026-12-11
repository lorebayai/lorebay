# Sign in

The Sign in screen's states and their Storybook stories. [Accounts screens](../overview.md) explains the marks they use.

## Sign in

The sign-in page at `lorebay.example.com/sign-in`, which a signed-out
link to a page behind sign-in opens first. Signing in or switching to
[Sign up](../sign-up/wireframes.md#sign-up-1) keeps the destination. Forgot your password? opens recovery.
An unconfirmed address sees Confirm your email first with Send it again.

Stories in Storybook

- Sign in
- Sign in on a phone
- Unconfirmed address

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
after the server address it completes. The rule is under the field before
anything is refused. A taken name keeps what was typed, gives the reason
under the field and offers a free suggestion that fills the field. With no
name to suggest, the field is empty and asks for one.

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
“Security check ready. Your details are kept.”

- Security check failed
- Checking
- Security check ready

## Sign in, the second step

Where the account store offers `second_step`, shown after the first step
to a person who has two-step sign-in on, for every way of signing in but a
passkey. The field takes a code as the account store gives it. Continue
runs when the last digit arrives, then the original destination opens.

Story: Sign in, the second step.

## Account deleted

The browser that deleted the account says "Your account is deleted" and
names each organization that keeps the person's work as a former member's.
Another browser that held the sign-in says "This account was deleted".
Continue signs that browser out and shows "Your account is deleted".
The completion view links to Create a new account.

Story: Account deleted.
