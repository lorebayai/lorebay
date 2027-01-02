# Spaces and history

**Applies to:** Self-hosted only.

Each key with its default, allowed values and meaning. To set a `lorebayd` key,
edit `lorebayd.json` or set its `LOREBAY__` variable (nested keys use `__`), then
restart `lorebayd`. [Change settings](../../server/set-up/settings.md) finds a key
by name or word. For the loading order, see [All settings](configuration.md).

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `history.changes` | `90d` | `1d` or more | How long events and Inbox updates are kept. |
| `history.audit_log` | `400d` | `1d` or more | How long organization audit log entries are kept. |
| `history.catch_up` | `14d` | `1s` to `history.changes` | How far back "what changed since" looks (unset: smaller of `14d` and `history.changes`). |
| `spaces.advanced.feed_mutes` | `100` | `1` to `500` | Maximum Feed mutes kept per person and namespace. |
| `spaces.advanced.home_pins` | `100` | `1` to `500` | Maximum pins kept on one person's Home. |
| `spaces.advanced.home_widgets` | `50` | `6` to `200` | Maximum widgets in a Home or space layout. |
| `spaces.advanced.home_filter_values` | `50` | `1` to `200` | Maximum filter values offered on Home. |
| `spaces.advanced.changes_grouped_within` | `30m` | `1m` to `24h` | Changes to the same item within this span share a card. |
| `spaces.advanced.knowledge_map_lines` | `200` | `20` to `2000` | Maximum lines shown in a space's Knowledge map. |
| `spaces.advanced.merge_words` | `2000` | `100` to `10000` | Changed words tracked in a Knowledge merge or comparison (`(N+1)^2 * 8` bytes of memory). |
| `spaces.advanced.old_names_kept` | `10` | `1` to `100` | Old slugs retained per namespace (lowering frees none; reaching the cap blocks new renames). |
| `spaces.advanced.neighbors_shown` | `60` | `10` to `500` | Neighboring entries shown around a proposed Knowledge entry in review. |
| `spaces.advanced.change_bars` | `5` | `1` to `8` | Default bar count for space change charts when omitted by the caller. |
| `spaces.advanced.diff.context` | `4` | `0` to `50` | Unchanged words kept beside each change in a diff. |
| `spaces.advanced.diff.fold_from` | `8` | `1` to `100` | Fewest unchanged words required before folding a diff section. |
| `spaces.advanced.diff.whole_from` | `200` | `100` to `10000` | Changed words past which a comparison stops folding unchanged sections. |
| `history.advanced.write_replay` | `30d` | `1d` to `365d` | How long an `Idempotency-Key` response is kept for replay. |
| `history.advanced.email_records` | `90d` | `30d` or more | How long sent email records are kept (also kept while their event exists). |
| `history.advanced.ended_sign_ins` | `30d` | `1s` to `3650d` | How long ended agent sign-in records are kept. |
| `history.advanced.ended_sessions` | `30d` | `1d` or more | How long ended or idle browser sessions are kept. |
| `history.advanced.unused_devices` | `400d` | `400d` or more | How long devices with no active sign-in are kept. |
| `history.advanced.old_setup_links` | `30d` | `1d` or more | How long expired setup links are kept. |
| `history.advanced.short_code_rest` | `180d` | `history.changes` or more | How long a new update's short code stays reserved (unset: larger of `180d` and `history.changes`). |
| `history.advanced.deletion_late.first` | `30m` | `5m` to `2h` | Delay past due before an hour-class deletion logs a warning. |
| `history.advanced.deletion_late.urgent` | `12h` | `3h` to `48h` | Delay past due before a day-class deletion logs an urgent warning. |
| `history.advanced.restore_mark_every` | `10s` | `1s` to `5m` | Interval between restore-mark writes. |
