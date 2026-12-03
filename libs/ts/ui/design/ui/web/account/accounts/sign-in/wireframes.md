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
