# Folder page

The Folder page screen's text wireframes, one state per heading. [Knowledge screens](../overview.md) explains the marks they use.


## Folder page

The raised sheet keeps a colored cover and a single active column.
On desktop the Knowledge toolbar stays above the sheet, and the folder
cover's menu offers New folder to editors.
Folders and Entries have separate headings, with Rules first at the root.
Knowledge and the parent have names on their strips. Up to two folders
before the parent have edge strips with names on hover and focus.
Each row fits one line, and the opened cover shows the full name.
Show more reveals the next group of entries. On a phone the folder
has a colored back header with its actions and Search. Its rows show one
level. When changes wait in that folder, the waiting line below the cover opens Review.
An empty folder centers a seal and offers New entry to people who can write.
On desktop, when read activity is shown but an existing folder has no reads,
the reading pane centers a No reads yet state. On a phone the folder's rows
fill that space. When read activity is disabled, the desktop pane centers an
invitation to open a folder or entry.

Stories in Storybook

- Folder page
- Four levels down
- Past 60 entries
- Several pages of long titles
- Empty folder
- Empty folder on a phone
- Folder without reads
- Folder without reads on a phone
- Folder with read activity disabled
- Search with results
- Search with a long question
- Search with a long question on a phone

## Search in a folder

Searching for `invoice` inside Pricing scopes the results to that folder
and its subfolders. Above the rows, a quiet line reads "4 found in
Pricing" beside a ghost button labelled "Search all Knowledge" that widens
the same query to the whole space's Knowledge library. When results span
several pages, the line reads "Searching in Pricing" instead of a count.
When nothing matches, the search field keeps its query and the centered seal
shows Clear search. A folder search also offers a quiet Search all Knowledge
button below it. When a question reaches the search limit, a muted
line directly under the box states that only the first 200 characters are
searched.

Stories in Storybook

- Search in a folder with results
- Search in a folder with results on a phone
- Search in a folder with no matches
- Search in a folder with no matches on a phone

## Root folder, the Rules filter

Rules comes first in Crew launch. Its limit line stands above
the rows with the sentence that says what agents read. Each Rule
opens at its own address.

Stories in Storybook

- Root folder, the Rules filter
- Rules near the limit
- Rules over the limit
