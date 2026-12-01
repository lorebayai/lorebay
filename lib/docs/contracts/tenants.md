# Tenants

- **Status:** Current
- **Level:** Contract
- **Parent:** [Library](../product/library.md)
- **Related:** [Access control](access-control.md),
  [Keys and references](keys-and-references.md),
  [Library architecture](../architecture/library.md)

> A tenant owns its spaces. A slug identifies one tenant, and a space key
> resolves only inside the caller's tenant.

## 1. Purpose

Products need the same tenant names and slug resolution for their agents,
pages and APIs while keeping each tenant's spaces separate.

## 2. Scope

This contract covers creating and renaming tenants, checking and resolving
slugs, batch reads and tenant-scoped space numbers.

It does not cover deleting tenants, a tenant's people or product addresses.

## 3. Creation and names

- **A tenant keeps its ID, name, slug, creator and creation time.** The product
  supplies its ID through the caller's `tenant_id`; the caller's `person_id`
  is the creator. Names contain non-whitespace content and at most 256 UTF-8
  bytes. They need not be unique. `TenantDetails` validates the name and slug.
- **Products authorize tenant operations**, as
  [Access control](access-control.md#4-permissions) defines.
- **Creation uses the product's handed transaction.** `create_tenant` can be
  followed by `create_space` using the same tenant ID and then operations
  inside that new tenant. The product commits all of them or rolls them all
  back. The handed transaction follows the
  [write entry contract](../architecture/library.md#71-run-one-write).
- **An existing tenant ID is refused** with `tenant.id_taken`. A current slug
  already claimed by another tenant is refused with `tenant.slug_taken`,
  carrying a free suggestion. The product rolls back on either error.

## 4. Slugs and renames

- **A slug has 1 to 63 lowercase ASCII letters, digits or hyphens**, starting
  and ending with a letter or digit. `TenantSlug` validates this shape;
  invalid names or slugs return `request.invalid_body`.
- **Reserved slugs are identical on every server.** Every one- and
  two-character slug is reserved, along with `home`, `inbox`, `feed`, `agents`,
  `settings`, `login`, `api`, `pricing`, `account`, `account-deleted`,
  `invitations`, `notifications`, `sign-in`, `sign-up`, `forgot-password`,
  `auth`, `privacy`, `terms`, `healthz` and `readyz`. `TenantSlug` rejects them
  for creation, rename and availability inputs; products use the same
  validation for configuration. A reserved slug returns `request.invalid_body`.
- **Availability concerns current slugs.** `tenant_slug_availability` returns
  whether the requested slug can be claimed. A taken one includes a free
  suggestion, adding a numeric suffix and shortening the stem as needed.
  The suggestion is free at the read's snapshot and is not reserved.
- **A rename replaces the name and current slug together.** It preserves the
  ID, creator, creation time and space numbers. Keeping the current slug while
  changing the name succeeds. Renaming is the first operation in its entry
  call; a missing caller tenant returns `tenant.not_found`.
- **An old slug still resolves to its tenant** and returns that tenant's
  current name and slug. A different tenant may claim it through creation or
  renaming. After that commit it resolves only to the new owner. Renaming
  back to a retained slug is also allowed.

## 5. Reads and space numbers

- **Tenant reads are batched.** `tenants_by_id` returns a map by requested ID;
  `tenants_by_slug` returns a map by requested slug, including retained slugs.
  Repeated inputs are deduplicated and missing values are omitted. These reads
  use the product's transaction and do not open their own.
- **Single-slug resolution answers not found.** `resolve_tenant_slug` returns
  `tenant.not_found` for an unknown slug.
- **Each tenant's spaces count from 1.** Concurrent creates in one tenant
  succeed with different numbers. Two tenants may each have `SPACE-1`; every
  space-number read and address carrying a space key uses the caller's tenant.
  A rolled-back create consumes no number. A missing tenant on space creation
  returns `tenant.not_found`.
