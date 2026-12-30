# Operator commands

Commands run by whoever operates the server's database, with no caller session:
no page, route, tool or role exposes them. Every command refuses a database held
after a restore (or whose configured blob store cannot be listed to check for
restore marks).

## Proof and recording rules

- Every command requires `--by <name>` and `--reason <text>`, both non-blank.
- `account export` and `account close` also require `--proof <text>` twice,
  distinct and non-blank. One proof is a way to reach the requester known before
  the request and learned without the mailbox or account. The sign-in mailbox
  counts once at most, and an export requires it.
- Do not put an email address or anyone's content in `--by`, `--reason` or either
  `--proof`.
- Every act is stored permanently in `operator_act` with its ID, command,
  `--by`, `--reason`, state and timestamps. Account acts also keep the account
  ID and proofs; a message keeps its hash and the fixed recipient IDs and
  delivery marks in `operator_act_recipient`. No retention or account deletion
  removes these records.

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

### Close an account

```bash
lorebayd account close <account> --by <name> --reason <text> --proof <text> --proof <text> --config /etc/lorebay/lorebayd.json
```

Starts a waiting close for a verified account (including stopped accounts). It
requires an email notifier offering Security email and `help_email` configured,
and refuses before any database write if either is missing. It records a
`waiting` act bound to the account ID and verified address key, mails the
address with `Reply-To` set to `help_email`, and starts the
`sign_in.advanced.operator_wait` timer (default and minimum `7d`, up to `90d`)
when the notifier accepts the mail. If delivery fails, the command prints
`unmailed=<address>` and leaves the wait unstarted, which blocks `act finish`.
Running `account close` again while a close is waiting returns the same act and
sends no second email.

Any sign-in, hosted session reuse, browser session use, CLI sign-in use, or
token refresh for the account marks `used_at` on the waiting act as it happens
(even when `last_used_at` does not advance). Agent token use does not mark it.

Replies sent to `help_email` do not stop the close automatically. Monitor
`help_email`, check it before running `act finish`, and run `act cancel` on any
reply from the person.

### Finish or cancel a waiting act

```bash
lorebayd act finish <act> --by <name> --reason <text> --config /etc/lorebay/lorebayd.json
lorebayd act cancel <act> --by <name> --reason <text> --config /etc/lorebay/lorebayd.json
```

`act cancel` marks a waiting act `cancelled` with the cancelling operator's
name, reason and time.

Before running `act finish`, confirm no reply arrived at `help_email`; if one
did, run `act cancel` instead. `act finish` checks and marks the act `finished`
in the same write that starts account deletion (with no step-up). It refuses if
the act is missing, not an `account_close`, not `waiting`, not mailed, earlier
than `wait_started_at + operator_wait`, used since start, or if the account's
verified address changed, or wherever the person's own deletion would be
refused (users file, Host preview refusal, Host
`allow_account_write(DeleteAccount)`, or goal departures). Events emitted by
the close carry `metadata.operator_act`, and each organization's audit log
shows actor `operator` with the operator's name and reason.

### Send a message to every account

```bash
lorebayd message send --subject <text> --body <file> --by <name> --reason <text> --config /etc/lorebay/lorebayd.json
lorebayd message send --subject <text> --body <file> --by <name> --reason <text> --confirm <count> --config /etc/lorebay/lorebayd.json
```

The first form prints `recipients=<n>` and sends nothing. Confirm that count
to fix the recipients by account ID and send each one a plain-text message.
The audience includes stopped accounts with verified addresses and excludes
unverified accounts and accounts being deleted. An account created afterwards
is never added. An address that becomes unverified, or an account being deleted
before its send, is skipped. Transactional email and `help_email` are required;
replies go to `help_email`.

The subject is one non-empty line within `operator.text_limit`, with no control
characters. The body file must be non-empty UTF-8, within `operator.body_limit`
(100,000 characters by default).
Its paragraphs are kept in both the plain-text and HTML mail. Each recipient's
footer explains why this email is always sent.

Run the same trimmed subject and exact body again to resume. A preview of an
existing message prints `act=<id> recipients=<fixed n> left=<pending n>`.
Confirmation must match that fixed count. Only pending recipients are sent:
each is marked before calling the provider, so stopping a run cannot cause a
second send to an address whose first send might have been accepted.

`not_sent=<account-id>` means a definite provider refusal; that recipient stays
pending. Rate limits or credential refusals stop the run and release its lease
so it can resume immediately. `possibly_sent=<account-id>` means the provider's
answer was uncertain, including a timeout, and that recipient is never retried.
`skipped=<account-id>` identifies an ineligible recipient. The final line is
`act=<id> sent=<n> possibly_sent=<n> skipped=<n> left=<n>`.

Two runs cannot send the same message concurrently. If a crashed run holds its
lease, wait until the printed time: a lease lasts the provider timeout plus
60 seconds and is renewed before every send. A completed message prints its
final counts without taking a lease or sending again.

### Restoring a database

Before releasing a restored database, copy operator act records and message
marks (`operator_act` and `operator_act_recipient`, preserving their IDs) from
the replaced database whenever it survives. If the replaced database
is lost, do not re-run any message started before the restore.

### List operator acts

```bash
lorebayd act list --by <name> --reason <text> --config /etc/lorebay/lorebayd.json
```

Lists every recorded operator act in ID order with its state, command, account
ID, operator name, reason, proofs and timestamps. Messages show `account=-`,
their hash, fixed recipient count, and recipient account IDs and delivery
states.
