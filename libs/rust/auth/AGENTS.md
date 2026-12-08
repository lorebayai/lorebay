Follow these playbook fragments:

- @../../../playbook/topics/seaorm.md

## Auth conventions

- Domain functions check permissions for the operations they own, using
  Core's permission rules and order of space and task checks.
- Library writes use Core's write entry and the transaction adapter
  supplied through `LibraryState`.
- Standalone credential bookkeeping (CLI sign-in, OAuth and device
  flows, token rotation, explicit credential revocation,
  expired-credential cleanup and last-use updates) commits in its own
  bounded `Database` transaction with no operation record and does not
  pass through the Host transaction adapter. Browser session creation
  and credential changes inside a library operation stay in that
  operation's transaction and commit through `LibraryState`.
