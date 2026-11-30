# lorebayd

- **Status:** Proposed
- **Level:** System
- **Parent:** [Lorebay](lorebay.md)
- **Related:** [System architecture](../architecture/system.md),
  [Identity](../architecture/identity.md),
  [Access control](../contracts/access-control.md)

> `lorebayd` is the self-hosted Lorebay server: one deployment gives a team
> the library's spaces, with its own sign-in, web pages and skill.
>
> Anyone who can sign in may create a space.

## 1. Purpose

`lorebayd` brings Lorebay to a team that wants no outside services: one
process holds the people who sign in, their spaces, the web pages they read
and the endpoints their agents call. What every server shares is in
[Lorebay](lorebay.md).

## 2. Scope

This doc covers what one `lorebayd` deployment carries and who may create a
space. How `lorebayd` is built is in
[System architecture](../architecture/system.md).

It does not cover the layout of the web pages.

## 3. What a deployment carries

- **One tenant.** Everyone who can sign in to a deployment is in its one
  tenant. Who can sign in is set by the users file
  ([Identity](../architecture/identity.md#3-accounts)).
- **Many spaces.** A deployment holds many spaces, and every person who can
  sign in may belong to several.
- **Web pages.** Deploying `lorebayd` gives the data, the APIs and the pages
  people read, from one process. See
  [System architecture](../architecture/system.md).
- **`v0.1.4` serves only the authorization and device sign-in pages.** The
  [`lorebay` CLI](../contracts/cli.md) and the skill's
  [README](../../skill/README.md) cover what the other pages will, and those
  pages come in a later release. The CLI shows people what they must act on,
  such as an outdated request, without relying on an agent's report. It
  prints references as plain text, without links
  ([Keys and references](../../lib/docs/contracts/keys-and-references.md#5-references)).

## 4. Creating a space

- **Anyone who can sign in may create a space**, and becomes its owner.
- **Space members.** Who is in a space with which role, and how
  that changes, is in [Access control](../contracts/access-control.md).
