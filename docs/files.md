# Files

People search a space's task files and links on the Files page (`?q=`) or with
`lorebay file search <words> --space <space>`.

On the Files page, the search words live in the address (`?q=`) with optional
sort (`best` match by default, or `newest` via `?sort=newest`) and task filter
(`?task=<id>`). Up to 20 files without a query, a search icon button opens the
search field in place; above 20 files or whenever `?q=` is present, the field
starts open. When a hit matches indexed stored text, the row shows how much of
the file was searched (for example, `Searched the first 1 MB`). If search fails
or `release.file_search` is off, the page keeps the query and shows a failed
state with `Load again` instead of reporting no matches. When `file_search` is
off, typing in the search field without `?q=` in the address still filters the
loaded files by task, name, title, summary, and link address.

## What search covers

Search matches each task file's key, title, file name, description, attached
text version, visible extracted text, task key and title, goal key and title,
agent name, vendor name and sponsor name. For links, it matches the link title,
summary, host and version.

Search does not read text from images and excludes hidden text runs. Stored
file text is indexed in the background up to the configured scanned-text limit
(at most the first 1 MB), so newly uploaded versions can take a short moment to
appear in text results and the effective searched prefix can be smaller than
1 MB when the configured limit is lower. PDF text is indexed only when every
page's text and visibility are verified; safely extracted Office text is
marked verified when it settles.

## Who can search

File search is for people only. Searches from agents are refused.

## Operators

File search is gated by `release.file_search` (currently off by default; set
`release.file_search = true` to enable it). After it is turned on, existing
eligible files have their text indexed in the background.
