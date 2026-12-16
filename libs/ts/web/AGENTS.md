Follow these playbook fragments:

- @../../../playbook/topics/brand.md
- @../../../playbook/topics/ui-workflow.md
- @../ui/design/DESIGN.md

## Web package conventions

- Views under `src/views/` take plain props and callbacks; pages under `src/next/` make every read and write through `src/server/caller.ts`.
- Each view has one story per state its frame in `libs/ts/ui/design/ui/web/` lists, named exactly as the frame names it, under the title the frame's folder path gives (`Account/Accounts/Sign in`).
- Stories take their people, agents, spaces and records from `src/sample/`, which builds on `@lorebay/ui/story-data`.
- A place a server fills stays empty in views; never draw a host's content inline.
