# People

- **Status:** Current
- **Level:** Contract
- **Parent:** [Library](../product/library.md)
- **Related:** [Access control](access-control.md), [Tenants](tenants.md),
  [Library architecture](../architecture/library.md)

> Products supply their people; the library keeps their names and records
> removal without losing the attribution on old work.

## 1. Purpose

Every product needs tenant people, stable person IDs and names on shared work.

## 2. Scope

This contract covers product-fed people, rename, reads and removal. Credentials
and memberships remain the product's records. It does not define a departure
rule, removal preview, holds or a general bring-back policy.

## 3. Records and feeds

- **A person has a stable product-supplied ID**, a tenant, exact username,
  displayed name, first-addition time and nullable removal time. Username and
  name must be nonempty without leading or trailing whitespace. Usernames are
  unique within a tenant, including removed records. Person IDs are globally
  unique across tenants.
- **Add, rename and remove take a handed write.** The product authorizes
  them as [Access control](access-control.md#4-permissions) defines, calls the
  entry once per transaction, and commits its own person effects with the
  library change. The
  [write entry](../architecture/library.md#71-run-one-write)
  limits later operations to tenants/spaces created by that entry call.
- **Add preserves identity.** Adding an unchanged active record changes
  nothing. Adding the same removed ID, username and name clears removal and
  preserves first-addition time; no credential or membership returns.
  An existing ID with different details returns `person.id_taken`;
  an occupied username returns `person.username_taken`.
- **Rename replaces username and name**, preserving ID and times. Removal
  retains names; the product's caller verification checks the removal state
  on every request. Missing or other-tenant IDs return `person.not_found`.
- **Removal locks the person before the product rows its cleanup deletes.**
  The Postgres lock is `FOR NO KEY UPDATE`: person changes exclude one another
  while foreign-key key-share checks can proceed. A product path that locks
  its own rows first must not lock the person afterwards. Removal marks the
  record in the same transaction as product cleanup. Repeating removal changes
  nothing. Content still refers to product person IDs without person foreign
  keys; tasks, results and historical attribution remain.

## 4. Reads

- **Record reads are tenant-scoped**, singly by ID or username, including
  removed people. Products can read all records to reconcile their source.
- **Names are resolved from records**, including removed people, in the
  existing operation transaction and in batches. A username filter resolves
  only inside the caller's tenant; an unknown username matches no work.
- **The active directory is paginated** in increasing username order, default
  20 and maximum 100. Its cursor binds to the caller and tenant. Invalid
  paging returns `request.invalid_query`. Permissions are defined only in
  [Access control](access-control.md#4-permissions); there is no new MCP tool.
