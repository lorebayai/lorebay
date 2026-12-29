# Knowledge

People and agents search a space's published Knowledge entries by keyword
through Knowledge search or `list_knowledge`.

## How keyword search matches

- Surrounding punctuation is stripped, while internal apostrophes stay attached
  (for example, `doctor's` stays whole and `cleared?` searches `cleared`).
- An entry matches when at least one distinct typed word matches its path,
  title, summary or body. Queries with no words left return an empty page
  after space access and cursor validation.
- Words of one or two non-CJK letters match only at word boundaries.
- Non-CJK three-character words and pure numbers match as substrings.
- Alphabetic words of 4 or more letters match at word boundaries as an exact
  word or as another word form sharing at least 4 leading letters with at most
  3 differing letters at the end on either word (for example, `card` and
  `cards`, or `clearing` and `cleared`).
- Chinese, Japanese and Korean text (including `〇`) matches as a substring, as
  before.
- Proposed and removed entries are excluded, and entries the caller may not
  read are filtered out before paging.

## Ranking and snippets

Entries are ordered by:

1. Entries matching every typed word exactly.
2. More distinct typed words matched.
3. More distinct typed words matched in the path, title or summary.
4. More exact word matches rather than shared-start form matches.
5. Entry ID.

When a matched word appears only in the body, the result includes a snippet
around the best such match, preferring an exact match line over an earlier
shared-start form match line.

## Operators

Knowledge search uses cursor version `3` for keyword searches. A keyword
cursor stays valid while the matching entries and their ranks are unchanged; if
an edit, move, addition or deletion changes them between pages, the server
returns `InvalidCursor` so the caller restarts the search without a cursor.
Snippet length is controlled by `core.knowledge_snippet_characters`.
