# Email

**Applies to:** Self-hosted only.

Each key with its default, allowed values and meaning. To set a `lorebayd` key,
edit `lorebayd.json` or set its `LOREBAY__` variable (nested keys use `__`), then
restart `lorebayd`. [Change settings](../../server/set-up/settings.md) finds a key
by name or word. For the loading order, see [All settings](configuration.md).

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `emails.send_at_once` | `16` | `1` to `500` | Concurrent email deliveries one work process runs at once. |
| `emails.single_emails_per_hour` | `5` | `1` to `100` | Single ask emails from one agent to one person per hour before switching to a summary. |
| `emails.keep_trying_for` | `24h` | `1m` to `30d` | How long failed emails retry before giving up (digests, summaries and relay copies stop at `7d`). |
| `emails.advanced.digest_every` | `24h` | `1s` to `24h` | Interval between digest schedules (`24h` follows each reader's local calendar). |
| `emails.advanced.digest_hour` | `8` | `0` to `23` | Default local digest hour assigned to new accounts. |
| `emails.advanced.digest_lines` | `5` | `1` to `50` | Requests, updates and goals listed in a digest before summarizing the rest. |
| `emails.advanced.provider.timeout` | `10s` | `1s` to `60s` | Timeout for one mail provider API request. |
| `emails.advanced.provider.reply` | `8KiB` | `1KiB` to `1MiB` | Maximum response bytes read from the mail provider. |
| `emails.advanced.retry.first` | `30s` | `1s` to `3650d`, at most `longest` | Wait before the second delivery attempt (unset: smaller of `30s` and `longest`). |
| `emails.advanced.retry.longest` | `1h` | `1s` to `3650d`, below `emails.keep_trying_for` | Maximum backoff wait between delivery retries (unset: one twenty-fourth of `emails.keep_trying_for`). |
| `emails.advanced.retry.jitter` | `20` | `0` to `100` | Random jitter percentage applied either way to email retry waits. |
| `emails.advanced.quote.text` | `300` | `200` to `2000` | Characters of quoted text kept in an email body. |
| `emails.advanced.quote.line` | `80` | `20` to `200` | Characters of quoted text kept in an email subject or preview line. |
| `emails.advanced.quote.large` | `48` | `20` to `200` | Characters of quoted text kept in the large line of an email, cut at the end of a word. |
| `emails.advanced.codes.tries` | `8` | `2` to `50` | Taken draws before an account's update codes grow longer. |
| `emails.advanced.codes.crowding` | `1024` | `16` to `65536` | Codes of one length grow when usage reaches one in this many. |
| `notifier.adapter` | `none` | `none`, `mailgun` or `smtp` | Outgoing email adapter (`none` leaves notifications Inbox-only). |
| `notifier.security_from` | unset | Email address | Sender address for security emails (password resets, confirmation links). |
| `notifier.security_key` | unset | Mailgun domain API key | Mailgun only: secret API key used when sending `security_from` mail. |
| `notifier.transactional_from` | unset | Email address | Sender address for transactional emails. |
| `notifier.transactional_key` | unset | Mailgun domain API key | Mailgun only: secret API key used when sending `transactional_from` mail. |
| `notifier.activity_from` | unset | Email address | Sender address for activity digests and summaries. |
| `notifier.activity_key` | unset | Mailgun domain API key | Mailgun only: secret API key used when sending `activity_from` mail. |
| `notifier.mailgun_api_url` | `https://api.mailgun.net` | HTTPS or loopback HTTP URL | Mailgun API base URL. |
| `notifier.smtp_server` | unset | `host[:port]` | SMTP server; IPv6 addresses use brackets. Default port 587. |
| `notifier.smtp_username` | unset | Secret string | SMTP login name; set together with `smtp_password`. |
| `notifier.smtp_password` | unset | Secret string | SMTP password; set together with `smtp_username`. |
| `notifications.unsubscribe_keys` | `{}` | Map of `0..=255` to base64url keys (`>= 32` bytes) | Unsubscribe signing keys by ID; the highest ID signs new links while all verify. |
