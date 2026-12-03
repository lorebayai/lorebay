Follow these playbook fragments:

- @../../../playbook/topics/seaorm.md

## Auth conventions

- Domain functions check permissions for the operations they own, using
  the library's permission rules and the Host's, in the library's order
  of space and task checks.
- Library writes use the library's write entry with the Host's transaction
  adapter.
