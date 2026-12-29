# Files

People search a space's task files and links with
`lorebay file search <words> --space <space>`.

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
