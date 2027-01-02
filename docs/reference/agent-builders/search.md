# How search works

**Applies to:** Lorebay Cloud and self-hosted.

Exact matching, ranking, visibility, snippet, and cursor rules for file search
and Knowledge keyword search. This page is for agent builders, script authors,
and anyone checking what a search finds.

## Files

### What search covers

File search is for people only; searches from agents are refused with
`caller.person_only` (HTTP `403`, exit `1`). Search finds only files and links
the caller may open in that space. People search a space's task files and links
on the Files page (`?q=`) or through the file search command in
[Command line](../scripts/cli.md).

Search matches each task file's key, title, file name, description, attached
text version, visible extracted text, task key and title, goal key and title,
agent name, vendor name, and sponsor name. For links, it matches the link
title, summary, host, and version.

Results are grouped by task (tasks with no matches are omitted, with each
task's match count shown) and ranked in priority order:

1. Exact key match (file, task, or goal key).
2. Name and metadata matches (keys and names match despite misspellings, with
   fewer mistakes ranked ahead of more).
3. Description matches.
4. Stored file text or attached text rendition matches.

On the Files page, the search words live in the address (`?q=`) with optional
sort (**Best match** by default, or **Newest** via `?sort=newest`) and task
filter (`?task=<id>`). Up to 20 files without a query, a search icon button
opens the search field in place; above 20 files or whenever `?q=` is present,
the field starts open. When a hit matches indexed stored text in a larger file,
the row shows how much of the file was searched (for example,
`Searched the first 1 MB`).

Search does not read text from images and excludes hidden text runs (text is
indexed after secret removal and hidden-text stripping). Stored file text is
indexed asynchronously in the background up to the configured scanned-text
limit (at most the first 1 MB), so newly uploaded versions can take a short
moment to appear in text results and the effective searched prefix can be
smaller than 1 MB when the configured limit is lower. PDF text is indexed only
when every page's text and visibility are verified; safely extracted Office
text is marked verified when it settles.

### Operators

File search is gated by `release.file_search` (on by default; set
`release.file_search = false` to disable it). Existing eligible files have
their text indexed in the background while `file_search` is enabled. If search
fails or `release.file_search` is off, the Files page keeps the query and shows
a failed state with **Load again** instead of reporting no matches. When
`release.file_search` is off, the search field stays hidden unless `?q=` is
present in the address.

## Knowledge

### How keyword search matches

Knowledge keyword search runs over one space or one folder, searching only
versions in force that the caller may read. Proposed and removed entries are
excluded, and entries the caller may not read are filtered out before counting
and paging.

- Surrounding punctuation is stripped, internal apostrophes stay attached
  (for example, `doctor's` stays whole and `cleared?` searches `cleared`), and
  duplicate folded words are collapsed.
- Queries with no words left return an empty page after space access and cursor
  validation.
- Words of 1 or 2 non-CJK characters containing a letter match only at word
  boundaries.
- Words without letters (such as pure numbers of any length) match as
  substrings and count as exact matches.
- Non-CJK words of 3 or more characters containing a letter match at word
  boundaries (CJK characters also act as boundaries) as the exact word, as an
  English word form sharing a base through endings (`'s`, `-s`, `-es`,
  `-ies`/`-ied`, `-ed`/`-ing`, such as `card` and `cards` or `clearing` and
  `cleared`), or as a start match where one word starts the other, the shorter
  has at least 6 characters, and at most 2 characters are added (such as
  `rechnung` and `rechnungen`, or `intern` and `internal`).
- Chinese, Japanese, and Korean text (including the ideographic zero
  character, U+3007) matches as a substring and counts as an exact match.
- How common a word is counts only over readable entries in the space or folder
  searched. When at least `core.knowledge_common_word_entries` entries are
  searched and more than `core.knowledge_common_word_percent` percent hold a
  word, that word is too common to count alone while any typed word is rarer.
  If every typed word is that common, all of them count. A search with a typo
  among common words answers empty because the mistyped rarer word matches no
  entry.

### Ranking and snippets

Each typed word gets an integer weight `((N + 1) / df).ilog2() + 1` over the
`N` readable entries searched (`df` is how many hold it); each weighted sum is
capped at `32,767`. Entries never rank by a model's guess. They are ordered by:

1. Entries matching every distinct typed word exactly.
2. Greater total weight of matched words.
3. Greater total weight matched exactly or by English ending form (ahead of
   start matches).
4. Greater total weight matched in the path, title, or summary.
5. Greater total weight matched exactly.
6. Entry ID.

When any typed word appears only in the body (neither path, title, nor
summary), the result includes a snippet from a body line holding at least one
finding word (a word not excluded by the common-word rule, or any typed word
when all typed words are common). Lines rank by:

1. More distinct finding words.
2. Greater total weight of all matched typed words on that line.
3. More distinct exact or English ending-form matches.
4. Earliest line.

A line holding no finding word is never quoted. The passage centers on the
strongest word on that line (highest weight, then longest, then strongest match
kind).

### Operators

Knowledge search uses cursor version `4` for keyword searches. Older or invalid
cursors are refused with HTTP `422` `validation.failed` (exit `2`), carrying a
field error on `cursor` with code `invalid`. An entry that changes, is added,
or is removed while someone pages can show up twice or be missed; searching
again shows it.

Snippet length is controlled by `core.knowledge_snippet_characters`, and
common-word thresholds by `core.knowledge_common_word_percent` (default `50`;
`100` turns it off) and `core.knowledge_common_word_entries` (default `10`).
See [All settings](../server-owners/configuration.md) for every search setting.
