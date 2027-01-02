# Text lengths

**Applies to:** Self-hosted only.

Each key with its default, allowed values and meaning. To set a `lorebayd` key,
edit `lorebayd.json` or set its `LOREBAY__` variable (nested keys use `__`), then
restart `lorebayd`. [Change settings](../../server/set-up/settings.md) finds a key
by name or word. For the loading order, see [All settings](configuration.md).

| Key | Default | Range | Meaning |
| --- | --- | --- | --- |
| `texts.title` | `200` | `20` to `1000` | Maximum characters for task, goal and checkpoint titles and milestone names. |
| `texts.note` | `20000` | `20` to `100000` | Maximum characters for task notes. |
| `texts.knowledge_entry` | `50000` | `20` to `100000` | Maximum characters in a Knowledge entry. |
| `texts.rules` | `10000` | `1000` to `100000` | Maximum characters in a space's rules (every agent reads a space's rules). |
| `texts.advanced.name` | `100` | `20` to `500` | Maximum characters in organization, space, person, agent and device names. |
| `texts.advanced.about` | `120` | `20` to `1000` | Maximum characters in short "about" summaries. |
| `texts.advanced.summary` | `500` | `20` to `1000` | Maximum characters in file descriptions and file link summaries. |
| `texts.advanced.suggestion` | `2000` | `1` to `2000` | Maximum characters in a member suggestion sent to a working task. |
| `texts.advanced.reason` | `2000` | `200` to `100000` | Maximum characters in request, decision and plan revision reasons. |
| `texts.advanced.brief` | `4000` | `20` to `100000` | Maximum characters in task briefs, including tasks in a goal's plan. |
| `texts.advanced.comment` | `5000` | `20` to `20000` | Maximum characters in a single comment. |
| `texts.advanced.personal_context` | `2000` | `20` to `100000` | Maximum characters in a personal context entry. |
| `texts.advanced.knowledge_path` | `200` | `20` to `500` | Maximum characters in a Knowledge entry path. |
| `texts.advanced.link.address` | `2KiB` | `256B` to `2500B` | Maximum UTF-8 bytes in a stored link URL. |
| `texts.advanced.link.detail` | `255B` | `20B` to `1000B` | Maximum UTF-8 bytes in a stored link detail label. |
| `texts.advanced.passage` | `300` | `20` to `1000` | Maximum characters in a quoted text passage. |
| `texts.advanced.unit` | `32` | `8` to `100` | Maximum characters in a budget unit label. |
| `texts.advanced.search` | `200` | `20` to `1000` | Maximum characters in search and list filter queries. |
| `texts.advanced.cut.title` | `200` | `20` to `1000`, at most `texts.title` | Maximum characters for titles in session start texts and email subjects (unset: smaller of `200` and `texts.title`). |
| `texts.advanced.cut.label` | `60` | `20` to `1000` | Maximum characters for link target labels in fresh sign-in prompts. |
