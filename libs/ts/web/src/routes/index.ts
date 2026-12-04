/** Permissions Core's namespace read can grant. */
export const permissions = [
  "read_tenant",
  "manage_tenant",
  "manage_members",
  "manage_agents",
  "read_audit_log",
  "export_org",
  "read_content",
  "write_content",
] as const;

/** A namespace permission shared routes may require. */
export type Permission = (typeof permissions)[number];

/** Live update kinds that may cause a shared page to refresh. */
export const hintKinds = [
  "inbox",
  "requests",
  "tasks",
  "goals",
  "knowledge",
  "files",
  "spaces",
  "members",
  "agents",
  "comments",
  "pins",
  "feed",
  "figures",
  "audit",
  "presence",
  "display",
  "access",
] as const;

/** The kind of live update a page's data responds to. */
export type HintKind = (typeof hintKinds)[number];

export { isReserved, reservedWords } from "./reserved";
