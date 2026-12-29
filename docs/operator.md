# Operator commands

Commands run by whoever operates the server's database, with no caller session:
no page, route, tool or role exposes them. Every command refuses a database held
after a restore (or whose configured blob store cannot be listed to check for
restore marks).

## Proof and recording rules

- Every command requires `--by <name>` and `--reason <text>`, both non-blank.
- `account export` also requires `--proof <text>` twice, distinct and non-blank.
  One proof is a way to reach the requester known before the request and learned
  without the mailbox or account. The sign-in mailbox counts once at most, and an
  export requires it.
- Do not put an email address or anyone's content in `--by`, `--reason` or either
  `--proof`.
- Every act is stored permanently in `operator_act` with its ID, command, target
  account ID, proofs, `--by`, `--reason`, state and timestamps. No retention or
  account deletion removes it.

## Commands

### Export an account

```bash
lorebayd account export <account> --to <file> --by <name> --reason <text> --proof <text> --proof <text> --config /etc/lorebay/lorebayd.json
```

`<account>` is either an account UUID or a verified email address. An unverified,
stopped or deleting account is refused before anything is written or recorded.

The command:

1. Re-applies the erasure journal (when configured), checks restore marks, and
   creates `--to` with owner-only permissions (`0600` on Unix); an existing path
   or symlink is refused before recording the act.
2. Locks the account, confirms eligibility and the resolved address binding, and
   records the act as `started`.
3. Collects the account's allowlisted records and any Host records in one read
   snapshot, rechecking eligibility and address binding. Secrets, hashes, codes,
   space content, Personal context and Inbox items are excluded.
4. Writes the JSON file and syncs it to disk, then marks the act `done` and
   appends the `account.exported` account event in one write (rechecking the
   account, address binding, and that no tenant that supplied live fields was
   deleted during the export). Any failure before this commit removes the file
   and leaves the act incomplete; if removing the file fails, the command prints
   the cleanup error and path so the operator can remove it.
5. Sends one security notice email if the server offers Security email, keeping
   the completed file and printing the address if delivery fails.

The operator sends the file only to that verified address after confirming it
still resolves to the same account ID. Someone who lost access to the mailbox
receives no copy.

### List operator acts

```bash
lorebayd act list --by <name> --reason <text> --config /etc/lorebay/lorebayd.json
```

Lists every recorded operator act in ID order with its state, command, account
ID, operator name, reason, proofs and timestamps.
