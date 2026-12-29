# Configuration reference

The web settings below control list sizes, live update waits and form delays.
Durations are whole numbers with `ms`, `s`, `m`, `h` or `d`, matching the
server's configuration grammar. Empty values are invalid, not unset.

At startup, the web process validates all shared settings, any host schema
declared on `Host.environment`, cross-field relations and every `WEB__` key in
the environment at once. Unknown or invalid `WEB__` keys stop the process and
print one line per problem naming the keys only, never values.

## Web

`WEB__API__TIMEOUT` bounds JSON API calls that pass no explicit timeout; live
streams follow the browser's request signal. `WEB__API__PASSWORD_TIMEOUT_MS`
keeps its own name, millisecond unit and `15000` default and applies only to
password saves; the two timeouts are independent.

List sizes and `WEB__LISTS__SPACES_AT_ONCE` are capped at `100`, the smallest
largest page a server allows.

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `WEB__API__TIMEOUT` | `10s` | `1s` to `5m` | Wait for JSON API calls that pass no explicit timeout. |
| `WEB__LISTS__ROWS` | `20` | `1` to `100` | Rows per page in task, goal, member, outline, results and personal-update lists. |
| `WEB__LISTS__CARDS` | `12` | `1` to `100` | Cards per page in the spaces directory. |
| `WEB__LISTS__KNOWLEDGE_ROWS` | `60` | `1` to `100` | Entries per page in a knowledge library column. |
| `WEB__LISTS__LARGE_ROWS` | `50` | `1` to `100` | Task groups per page in Files (each group may hold several files), rows per page in Inbox (Waiting on you, New for you and All) and displayed rows per page in Audit log. The Feed unseen view caps at `50` even if set higher. |
| `WEB__LISTS__AUDIT_ROWS` | `100` | `1` to `100` | Audit events read per API call. |
| `WEB__LISTS__SPACES_AT_ONCE` | `8` | `1` to `100` | Spaces read at once when loading Feed actor filter menus. |
| `WEB__LISTS__SEARCH_AFTER` | `20` | `1` to `100` | Row count above which a list shows search and filters alongside Display. |
| `WEB__LISTS__WAITING_PAGES` | `5` | `1` to `20` | Maximum pages of `100` tasks read up front per waiting group on the Tasks page. |
| `WEB__LIVE__RECONNECT_FIRST` | `1s` | `100ms` to `1h` | First retry delay after a dropped live stream or page read. |
| `WEB__LIVE__RECONNECT_LONGEST` | `30s` | `100ms` to `1h` | Longest retry delay, at least `WEB__LIVE__RECONNECT_FIRST`. |
| `WEB__LIVE__HINT_GAP` | `1s` | `1s` to `1m` | Minimum gap between refreshes per hint kind. Time-sensitive kinds (`inbox`, `display`, `feed`, `access`, `members`, `scope_lost`, `resync`, `open`) cap at `1s`. |
| `WEB__LIVE__RECHECK` | `10s` | `1s` to `5m` | Deadline for rechecking access on a live outline. |
| `WEB__LIVE__SESSION_CHECK` | `30s` | `1s` to `5m` | How often an open web page checks whether its sign-in still works. |
| `WEB__LIVE__CLOCK` | `60s` | `1s` to `1h` | Interval between clock ticks on the live task view. |
| `WEB__FORMS__SEARCH_DELAY` | `180ms` | `1ms` to `10s` | Delay before committing a search query on My agents and the Knowledge page. |
| `WEB__FORMS__TOAST` | `10s` | `1s` to `10m` | Duration for the planned 10-second toast messages, including Undo toasts and ordinary long messages. Separate inline decision windows and default 5-second toasts stay unchanged. |
| `WEB__FORMS__BOT_CHECK_WAIT` | `15s` | `1s` to `5m` | Wait for bot-check script loading and challenge responses. |
| `WEB__FORMS__SEEN_DELAY` | `55ms` | `1ms` to `10s` | Batching delay before sending Feed seen marks. |
| `WEB__FORMS__DECISION_PRESS_DELAY` | `600ms` | `0ms` to `5s` | How long a decision button that has just appeared takes no pointer press, so a second press can't decide the next request. |
| `WEB__FORMS__DIFF_CELLS` | `250000` | `1` to `10000000` | Alignment-cell budget before diff views fall back to ordered anchors. |
