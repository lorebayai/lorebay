Follow these playbook fragments:

- @../../../playbook/topics/seaorm.md

## Auth conventions

- Domain functions check permissions for the operations they own, using
  Core's permission rules and order of space and task checks.
- Library writes use Core's write entry and the transaction adapter
  supplied through `LibraryState`.
