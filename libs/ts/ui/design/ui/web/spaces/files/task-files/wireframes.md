# A task's files

The A task's files screen's states and their Storybook stories. [Files screens](../overview.md) explains the marks they use.

## A task's files

T-19’s Files tab groups its rows as For review, Supporting, and Links. Version 2 appears once above the three requested files. Each kind has its own cover.

Story: A task's files.

T-73’s submitted Version 3 opens the original Launch deck copy from its row.
When a newer copy is available, its link sits beside the row’s existing actions.

Stories: Newer copy ·
Phone ·
Restored copy ·
Restored copy on a phone.

## A file added by a person

A file a person added appears under Supporting, with their name on the row.
It is part of the task's files and stays outside its result.
On the Done task, Supporting follows the result, separate from its review files.

Stories: A file added by a person · A file added by a person on a phone.

## Adding a file

A writer viewing a Planned, Working, Waiting, or Done task on its page (current version) sees a quiet Add a file button in the Files tab (or beside Supporting on a Done task). On Working and Waiting tasks, the Files tab appears when adding is allowed or a person has added a file (including for Viewers in the latter case). Viewers, the Tasks side panel, History, archived or held spaces, earlier result versions, failed tasks, and canceled tasks see no upload control.

- **With files:** the button sits inline on the Supporting heading row (including when another group such as Requested comes first), and the whole panel accepts dropped files (outlined while dragging).
- **Empty on a computer:** a dashed drop area reads "Drop a file here, or choose one". On a phone, the button appears alone.
- **Done task with no added files:** a Supporting heading with the button, without the dashed drop area.
- **Sending:** each file sits in a 56px row with its 36px kind glyph, truncated name, and a 3px progress bar along the bottom edge (indeterminate for single-part files up to 5 MiB, determinate above), with no size line or percentage. A file the server is still scanning stays in this state.
- **Refused:** shows "Too big" for 413/oversized responses, "Not allowed" for 403, or the server's sentence, with a dismiss icon button.
- **Connection failure:** shows "No connection" with "Send again", resuming from the bytes already received. Other recoverable failures show their reason with "Try again". A row whose local file is missing can be dismissed.
- **Unknown outcome:** when no answer says whether the file was added and the task's files don't list it, shows "Not clear yet whether this was added." with "Try again", which asks about the same upload again. The row settles by itself once the files list it.
- **Completed:** plain sent rows show "Refresh" and dismiss until the refreshed file list includes them.
- **Renamed:** a file saved under another name than the chosen one keeps its row with both names and dismiss.

Stories: Add a file · Add a file on a phone · Add a file · Empty · Add a file · Empty on a phone · Add a file · Sending · Add a file · Sending on a phone · Add a file · Renamed · Add a file · Renamed on a phone · Add a file · Secret refusal · Add a file · Secret refusal on a phone · Add a file · Connection failure · Add a file · Connection failure on a phone · Add a file · Unknown outcome · Add a file · Unknown outcome on a phone · Add a file · Done task · Add a file · Done task on a phone · Add a file · Working task · Add a file · Working task on a phone.

## A task's drafts

The Working block shows the result so far as a draft file row.

Story: A task's drafts.
