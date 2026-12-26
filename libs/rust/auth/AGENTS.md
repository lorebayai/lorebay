Follow these playbook fragments:

- @../../../playbook/topics/seaorm.md

## Auth conventions

- Domain functions check permissions for the operations they own, using
  Core's permission rules and order of space and task checks.
- Library writes use Core's write entry and the transaction adapter
  supplied through `LibraryState`.
- Standalone credential bookkeeping (CLI sign-in, OAuth and device code
  request, poll and exchange, token rotation, explicit credential
  revocation and last-use updates) commits in its own bounded `Database`
  transaction with no operation record and does not pass through the Host
  transaction adapter. Browser session creation, device sign-in decisions
  (recorded as `CreateCliSignIn`), ending a CLI sign-in by its ID (recorded as
  `DeleteCliSignIn`) and credential changes inside a library operation stay in
  that operation's transaction and commit through `LibraryState`.
- Expired-credential cleanup takes its owner lock (when applicable) inside
  a bounded `Database` transaction and commits each non-empty batch
  through `LibraryState::finish_write` and the Host transaction adapter,
  recording a `WriteOperation` entry for each removed row.
- Sign-up, sign-in and password reset must look the same to the caller whether
  or not the address has an account: the answer, its time and its limits.
  The one exception is time: after `sign_in.advanced.password_hash` changes,
  a wrong password can take longer or shorter for an account until it next
  signs in. An unconfirmed sign-up owns only its Personal namespace and
  username; discard frees that username.
- An operation must check the caller's right before it asks for a fresh
  sign-in.
