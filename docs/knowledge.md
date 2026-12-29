# Knowledge

People and agents search a space's published Knowledge entries by keyword
through Knowledge search or `list_knowledge`.

## How keyword search matches

- Surrounding punctuation is stripped, while internal apostrophes stay attached
  (for example, `doctor's` stays whole and `cleared?` searches `cleared`).
- An entry matches when at least one distinct typed word matches its path,
  title, summary or body. Queries with no words left return an empty page.
- Non-CJK words match at word boundaries only. Words of fewer than 4 letters
  and pure numbers match only as whole words.
- Alphabetic words of 4 or more letters also match other word forms that share
  a start of at least 4 letters with at most 3 differing letters at the end on
  either word (for example, `card` and `cards`, or `clearing` and `cleared`).
- Chinese, Japanese and Korean text matches as a substring, as before.
- Proposed and removed entries are excluded, and entries the caller may not
  read are filtered out before paging.

## Ranking and snippets

Entries are ordered by:

1. More distinct typed words matched.
2. More distinct typed words matched in the path, title or summary.
3. More exact word matches rather than shared-start form matches.
4. Entry ID (so moving or renaming an entry never repeats or skips a page).

When a matched word appears only in the body, the result includes a snippet
around the best such match, preferring an exact match over a shared-start form.

## Operators

Knowledge search uses cursor version `3` for keyword searches; clients holding
an older keyword cursor must restart the search without a cursor.
