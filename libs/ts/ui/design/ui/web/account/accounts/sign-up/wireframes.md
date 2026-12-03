# Sign up

The Sign up screen's states and their Storybook stories.
[Accounts screens](../overview.md) explains the marks they use.

## Sign up

The sign-up page at `lorebay.example.com/sign-up`. An OIDC provider
needs no email confirmation when it reports the address as verified. Any
other address is refused with a line above the email form, such as
"<Provider> didn't share a verified email address, so sign up with your
email instead.", naming the provider. The lead asks for the address a
setup link names when the page opens from one, and the setup link opens
once the account is made. Below the lead sits its `signUpNotice` place,
where a server may add a notice line above the form.

Stories in Storybook

- Sign up
- Sign up on a phone
- Sign up from a setup link
- Unverified provider address

## The security check failed

Where the server runs a bot check on sign-up and it fails, Sign up shows
“We couldn’t finish the security check. Your details are kept.” with Try
again below the lead. Try again repeats the check and keeps the typed
values. The submit action reads “Checking…” during the retry. After it
passes, the status reads “Security check ready. Your details are kept.”

- Security check failed
- Checking
- Security check ready

## Sign up, check your email

After an email sign-up, the page names the submitted address, such as
`elena@rowanfield.example`, and reads the same for every address. Change
it opens Sign up with the name and address filled in and stops the link.

Stories in Storybook

- Check your email
- Check your email on a phone

## Confirm an email link

Emailed links for sign-up, recovery and email changes open a Confirm
page. Confirm finishes sign-up, opens Set a new password for recovery,
or confirms an address for an email change. After the first email change
confirmation, the page asks the person to open the link sent to their
other address. An expired or used link leaves the address out. Send a
new link opens Sign up or Forgot password.

Stories in Storybook

- Confirm the link
- Confirm the link on a phone
- Confirm an email change
- Confirm the other address
- Expired link
