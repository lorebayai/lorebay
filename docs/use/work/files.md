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
off, the search field stays hidden unless `?q=` is present in the address.

## Who can search

File search is for people only. Searches from agents are refused.

For what search covers and operator settings, see
[How search works](../../reference/agent-builders/search.md#files).
