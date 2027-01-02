# Operator commands

Commands run by whoever operates the server's database, with no caller session:
no page, route, tool or role exposes them. Every command refuses a database held
after a restore (or whose configured blob store cannot be listed to check for
restore marks).

## Proof and recording rules

- Every command requires `--by <name>` and `--reason <text>`, both non-blank.
- `account export`, `account close` and `org owner` require `--proof <text>`
  twice, distinct and non-blank. One proof is a way to reach the requester known
  before
  the request and learned without the mailbox or account. The sign-in mailbox
  counts once at most, and an export requires it.
- Do not put an email address or anyone's content in `--by`, `--reason` or either
  `--proof`.
- Every act is stored permanently in `operator_act` with its ID, command,
  `--by`, `--reason`, state and timestamps. Account and org acts also keep the
  account ID, org ID when present and proofs; a message keeps its hash and fixed
  recipient IDs and delivery marks in `operator_act_recipient`. No retention or
  account deletion removes these records.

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

### Give an org a new owner

```bash
lorebayd org owner <org> <account> --by <name> --reason <text> --proof <text> --proof <text> --config /etc/lorebay/lorebayd.json
```

`<org>` accepts a UUID or a current or kept slug; `<account>` accepts a UUID or
verified email address. A Personal namespace, an unverified, stopped or deleting
target account, or a held database is refused. Security email and `help_email`
are required before any database write.

The command records a waiting act, prints its org and account IDs, and mails
the target, admins and additional Host objectors, once per account. Stopped
admins receive notices too. The wait begins after the notifier has
answered every recipient and accepted at least one notice. Refused deliveries
print `unmailed=<address>`; admins or objectors without a verified address, or
Host objectors outside the org, print `unmailed=<account_id>`. Running the start
again returns the same waiting act and sends no second email.

The org's active admins stop the act by signing in or using a session. A Host
may supply its own objectors through `OperatorHooks::org_objectors`; this hook
only reads and takes no locks. Replies to `help_email` require the operator to
cancel the act, as for account close.

Finish refuses before the wait ends, after an objector's use, after a target
address change, or while any current objector was not mailed successfully.
Otherwise it adds or restores the target if needed, past Host member limits,
and makes them an admin. `OperatorHooks::org_owner` may assign the Host's owner
role in the same write; the hook must finish the write and stamp any events it
adds with `metadata.operator_act`. The org's current admins other than the new
one receive the done notice; delivery failures are printed. Core events name
the server's operator in the audit log.

### Delete an org

```bash
lorebayd org delete <org> --by <name> --reason <text> --config /etc/lorebay/lorebayd.json
```

`<org>` accepts a UUID or a current or kept slug; no `--proof` is required.
A Personal namespace, the server's one configured org when `org.bootstrap` is
enabled, a held database, or any refusal from the deletion preview or Host
deletion is refused at the start and in the deleting write. Security email and
`help_email` are required before any database write.

The command prints the server-form preview counts and any Host preview lines,
records a waiting act, and mails everyone in the org (including stopped
accounts), saying how long is left to export
(`sign_in.advanced.operator_wait`). When the org has neither recipients to mail
nor objectors, the wait starts immediately. Refused deliveries print
`unmailed=<address>`; members without a verified address, or Host objectors
outside the org, print `unmailed=<account_id>`. Running the start again prints
the preview and returns the same waiting act without sending another email.

Anyone in `org_objectors` (the org's active admins by default) stops the act by
signing in or using a session; replies to `help_email` require cancelling with
`act cancel`.

Finish refuses before the wait ends, after an objector's use, while any current
objector was not mailed successfully, or where the preview, `org.bootstrap`,
`allow_server_write`, or `OperatorHooks::org_deletion` refuses. Otherwise it
runs the Host's deletion hook or deletes the tenant, stamps
`metadata.operator_act`, journals the erasure, and everyone in the org receives
the deletion notice naming the server's operator.

### Finish or cancel a waiting act

```bash
lorebayd act finish <act> --by <name> --reason <text> --config /etc/lorebay/lorebayd.json
lorebayd act cancel <act> --by <name> --reason <text> --config /etc/lorebay/lorebayd.json
```

`act cancel` marks a waiting act `cancelled` with the cancelling operator's
name, reason and time.

Before running `act finish`, confirm no reply arrived at `help_email`; if one
did, run `act cancel` instead. `act finish` checks and marks the act `finished`
in the write that carries it out (with no step-up). An account close refuses if
the act is missing, not `waiting`, not mailed, earlier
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

### Erase one record field

```bash
lorebayd record erase <record> --field <field> --by <name> --reason <text> --config /etc/lorebay/lorebayd.json
lorebayd record erase <record> --field <field> --by <name> --reason <text> --confirm <record-id> --config /etc/lorebay/lorebayd.json
```

The first form prints the record ID, key, kind, space ID and field without
changing content. Use a task's public ID, a task, checkpoint or result UUID,
or a task or suggestion short link. Confirm with the record ID it prints.
An unknown field is refused with the supported fields. Goals and requests
are refused as not yet erasable.

Task fields include `title`, `brief`, `state_reason`, `failure.tried`,
`failure.needs`, `failure.next`, `side_effects`, `cancel_words`, and
`suggestions.<n>.words` or `.reason`. Checkpoints support `headline` and
`body`. Results support `headline`, `next`, `confidence_reason`, and text
in `decisions.<n>`, `open_notes.<n>`, `verified.<n>`, their
`outcomes.<m>`, and `verdicts.<n>.reason`. List numbers are the record's
stored numbers or sequences. Codes and empty fields cannot be erased.

Confirmation permanently replaces the field, its earlier versions and stored
copies with `Erased by the server's operator · <Mon D>`, using the UTC date.
Keys, state, authors and verdict choices stay. Archived and held spaces are
included. Exports containing the record are refused immediately; future
exports contain the replacement. Sent mail cannot be recalled. When the
operator first erases the `prompt` or an option's `label` on an open agent
Question, the asking agent's next readable response tells it once to withdraw
the request and ask again; closed Questions and later erasures on the same
Question add no notice.

The space's Owners and the writer, or the writing agent's sponsor, receive
an Inbox notice with the reason. Removed and stopped recipients are included;
accounts being deleted are excluded. Verified addresses also receive
Transactional email when available. Notices identify no record or space.
`unmailed=<address>` means a notice remains pending. Repeat the command to
finish pending notices and journal writes without erasing again.

With an erasure journal, replay after a restore reapplies the replacement to
the rows the backup holds. Without one, the preview warns that an older backup
brings the text back. Purge leaves edits made after erasure alone.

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
ID, org ID when present, operator name, reason, proofs when present, and
timestamps. Messages show `account=-`, their hash, fixed recipient count, and
recipient account IDs and delivery states. Erasures show `target=<kind>:<id>`
and `field=<field>`.
