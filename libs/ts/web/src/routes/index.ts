import type { Surface } from "../api/discovery";
import type { HostRoute } from "../host";
import { isReservedRoot } from "./reserved";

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
  "tenant",
  "access",
] as const;

/** The kind of live update a page's data responds to. */
export type HintKind = (typeof hintKinds)[number];

export { isReserved, reservedWords } from "./reserved";

/** Who can open a shared page. */
export type Audience =
  | "signed_out"
  | "signed_in"
  | "any"
  | "space_lead"
  | { permission: Permission };

export type NavPlace =
  "rail" | "spaces" | "tabs" | "settings" | "namespace_settings";

export type RouteEntry = {
  path: string;
  surface: Surface;
  audience: Audience;
  frame: "shell" | "standalone";
  nav?: NavPlace;
  hints: readonly HintKind[];
  searchName?: string;
};

const sharedRoutes = {
  start: {
    path: "/",
    surface: "web",
    audience: "any",
    frame: "standalone",
    hints: [],
  },
  sign_in: {
    path: "/sign-in",
    surface: "sign_in",
    audience: "any",
    frame: "standalone",
    hints: [],
  },
  second_step: {
    path: "/sign-in/second-step",
    surface: "second_step",
    audience: "any",
    frame: "standalone",
    hints: [],
  },
  sign_in_username: {
    path: "/sign-in/username",
    surface: "sign_in",
    audience: "signed_in",
    frame: "standalone",
    hints: [],
  },
  cli_code: {
    path: "/sign-in/code",
    surface: "cli_sign_in",
    audience: "any",
    frame: "standalone",
    hints: [],
  },
  setup_link: {
    path: "/sign-in/setup",
    surface: "sign_in",
    audience: "any",
    frame: "standalone",
    hints: [],
  },
  sign_up: {
    path: "/sign-up",
    surface: "sign_up",
    audience: "signed_out",
    frame: "standalone",
    hints: [],
  },
  forgot_password: {
    path: "/forgot-password",
    surface: "recovery",
    audience: "any",
    frame: "standalone",
    hints: [],
  },
  new_password: {
    path: "/forgot-password/new-password",
    surface: "recovery",
    audience: "signed_in",
    frame: "standalone",
    hints: [],
  },
  auth_confirm: {
    path: "/auth/confirm",
    surface: "sign_in",
    audience: "any",
    frame: "standalone",
    hints: [],
  },
  connector: {
    path: "/auth/connector/[tool]",
    surface: "connector",
    audience: "any",
    frame: "standalone",
    hints: [],
  },
  consent: {
    path: "/oauth/authorize",
    surface: "oauth",
    audience: "any",
    frame: "standalone",
    hints: [],
  },
  api_reference: {
    path: "/docs/api",
    surface: "api_reference",
    audience: "any",
    frame: "standalone",
    hints: [],
    searchName: "API reference",
  },
  unsubscribe: {
    path: "/notifications/unsubscribe",
    surface: "unsubscribe",
    audience: "any",
    frame: "standalone",
    hints: [],
  },
  account_deleted: {
    path: "/account-deleted",
    surface: "account_deletion",
    audience: "any",
    frame: "standalone",
    hints: [],
  },
  request_link: {
    path: "/r/[token]",
    surface: "short_links",
    audience: "any",
    frame: "standalone",
    hints: [],
  },
  goal_link: {
    path: "/g/[token]",
    surface: "short_links",
    audience: "any",
    frame: "standalone",
    hints: [],
  },
  step_up_link: {
    path: "/u/[token]",
    surface: "step_up",
    audience: "any",
    frame: "standalone",
    hints: [],
  },
  consent_link: {
    path: "/c/[token]",
    surface: "oauth",
    audience: "any",
    frame: "standalone",
    hints: [],
  },
  task_link: {
    path: "/t/[token]",
    surface: "short_links",
    audience: "signed_in",
    frame: "shell",
    hints: [],
  },
  space_link: {
    path: "/s/[token]",
    surface: "short_links",
    audience: "signed_in",
    frame: "shell",
    hints: [],
  },
  knowledge_link: {
    path: "/k/[token]",
    surface: "short_links",
    audience: "signed_in",
    frame: "shell",
    hints: [],
  },
  file_link: {
    path: "/f/[token]",
    surface: "short_links",
    audience: "signed_in",
    frame: "shell",
    hints: [],
  },
  suggestion_link: {
    path: "/n/[token]",
    surface: "short_links",
    audience: "signed_in",
    frame: "shell",
    hints: [],
  },
  home: {
    path: "/home",
    surface: "home",
    audience: "signed_in",
    frame: "shell",
    nav: "rail",
    hints: ["requests", "feed", "figures", "spaces", "pins", "display"],
    searchName: "Home",
  },
  inbox: {
    path: "/inbox",
    surface: "inbox",
    audience: "signed_in",
    frame: "shell",
    nav: "rail",
    hints: ["inbox", "requests", "tasks", "goals", "knowledge", "files"],
    searchName: "Inbox",
  },
  feed: {
    path: "/feed",
    surface: "feed",
    audience: "signed_in",
    frame: "shell",
    nav: "rail",
    hints: ["feed", "display"],
    searchName: "Feed",
  },
  my_agents: {
    path: "/agents",
    surface: "my_agents",
    audience: "signed_in",
    frame: "shell",
    nav: "rail",
    hints: [
      "agents",
      "requests",
      "figures",
      "tasks",
      "spaces",
      "members",
      "display",
    ],
    searchName: "My agents",
  },
  agent: {
    path: "/agents/[name]",
    surface: "agent_view",
    audience: "signed_in",
    frame: "shell",
    hints: ["agents", "requests", "figures", "tasks", "spaces", "members"],
  },
  settings: {
    path: "/settings",
    surface: "profile",
    audience: "signed_in",
    frame: "shell",
    hints: [],
    searchName: "Settings",
  },
  settings_profile: {
    path: "/settings/profile",
    surface: "profile",
    audience: "signed_in",
    frame: "shell",
    nav: "settings",
    hints: ["display"],
    searchName: "Profile",
  },
  settings_security: {
    path: "/settings/security",
    surface: "sign_in_security",
    audience: "signed_in",
    frame: "shell",
    nav: "settings",
    hints: [],
    searchName: "Sign-in & security",
  },
  settings_notifications: {
    path: "/settings/notifications",
    surface: "notifications",
    audience: "signed_in",
    frame: "shell",
    nav: "settings",
    hints: [],
    searchName: "Notifications",
  },
  settings_appearance: {
    path: "/settings/appearance",
    surface: "appearance",
    audience: "signed_in",
    frame: "shell",
    nav: "settings",
    hints: ["display"],
    searchName: "Appearance",
  },
  settings_tokens: {
    path: "/settings/tokens",
    surface: "tokens",
    audience: "signed_in",
    frame: "shell",
    nav: "settings",
    hints: ["spaces"],
    searchName: "Tokens",
  },
  settings_webhooks: {
    path: "/settings/webhooks",
    surface: "webhooks",
    audience: "signed_in",
    frame: "shell",
    nav: "settings",
    hints: [],
    searchName: "Webhooks",
  },
  settings_export: {
    path: "/settings/export",
    surface: "profile",
    audience: "signed_in",
    frame: "shell",
    hints: [],
    searchName: "Export",
  },
  namespace: {
    path: "/[namespace]",
    surface: "namespace_page",
    audience: { permission: "read_tenant" },
    frame: "shell",
    hints: ["spaces", "knowledge", "requests", "members", "agents", "tenant"],
  },
  namespace_settings: {
    path: "/[namespace]/settings",
    surface: "namespace_settings",
    audience: { permission: "read_tenant" },
    frame: "shell",
    hints: ["members", "tenant"],
  },
  members: {
    path: "/[namespace]/settings/members",
    surface: "members",
    audience: { permission: "read_tenant" },
    frame: "shell",
    nav: "namespace_settings",
    hints: ["members", "agents", "tenant"],
    searchName: "Members",
  },
  member: {
    path: "/[namespace]/settings/members/[username]",
    surface: "members",
    audience: { permission: "read_tenant" },
    frame: "shell",
    hints: ["members", "agents", "tenant"],
  },
  audit_log: {
    path: "/[namespace]/settings/audit-log",
    surface: "audit_log",
    audience: { permission: "read_audit_log" },
    frame: "shell",
    nav: "namespace_settings",
    hints: ["audit", "agents", "members", "spaces", "tenant"],
    searchName: "Audit log",
  },
  agent_registry: {
    path: "/[namespace]/settings/agents",
    surface: "agent_registry",
    audience: { permission: "manage_agents" },
    frame: "shell",
    nav: "namespace_settings",
    hints: ["agents", "requests", "spaces", "members"],
    searchName: "Agents",
  },
  space: {
    path: "/[namespace]/[space]",
    surface: "space_pages",
    audience: { permission: "read_content" },
    frame: "shell",
    nav: "spaces",
    hints: ["goals", "tasks", "figures", "pins", "feed", "display"],
  },
  goals: {
    path: "/[namespace]/[space]/goals",
    surface: "space_pages",
    audience: { permission: "read_content" },
    frame: "shell",
    nav: "spaces",
    hints: ["goals", "requests"],
    searchName: "Goals",
  },
  goal: {
    path: "/[namespace]/[space]/goals/[key]",
    surface: "goal_page",
    audience: { permission: "read_content" },
    frame: "shell",
    hints: ["goals", "requests", "comments", "files"],
  },
  goal_history: {
    path: "/[namespace]/[space]/goals/[key]/history",
    surface: "goal_page",
    audience: { permission: "read_content" },
    frame: "shell",
    hints: ["goals"],
  },
  goal_live: {
    path: "/[namespace]/[space]/goals/[key]/live",
    surface: "live_view",
    audience: { permission: "read_content" },
    frame: "shell",
    hints: ["goals", "requests", "comments", "pins", "presence", "files"],
  },
  goal_check_file: {
    path: "/[namespace]/[space]/goals/[key]/checks/[check]/files/[...name]",
    surface: "space_pages",
    audience: { permission: "read_content" },
    frame: "shell",
    hints: ["files", "comments"],
  },
  tasks: {
    path: "/[namespace]/[space]/tasks",
    surface: "space_pages",
    audience: { permission: "read_content" },
    frame: "shell",
    nav: "spaces",
    hints: ["tasks", "requests"],
    searchName: "Tasks",
  },
  task: {
    path: "/[namespace]/[space]/tasks/[key]",
    surface: "space_pages",
    audience: { permission: "read_content" },
    frame: "shell",
    hints: ["tasks", "requests", "comments", "files"],
  },
  task_live: {
    path: "/[namespace]/[space]/tasks/[key]/live",
    surface: "live_view",
    audience: { permission: "read_content" },
    frame: "shell",
    hints: ["tasks", "requests", "comments", "pins", "presence", "files"],
  },
  knowledge: {
    path: "/[namespace]/[space]/knowledge/[[...path]]",
    surface: "space_pages",
    audience: { permission: "read_content" },
    frame: "shell",
    nav: "spaces",
    hints: ["knowledge", "requests", "comments"],
    searchName: "Knowledge",
  },
  files: {
    path: "/[namespace]/[space]/files",
    surface: "files_page",
    audience: { permission: "read_content" },
    frame: "shell",
    nav: "spaces",
    hints: ["files", "tasks", "requests"],
    searchName: "Files",
  },
  file: {
    path: "/[namespace]/[space]/files/[...path]",
    surface: "space_pages",
    audience: { permission: "read_content" },
    frame: "shell",
    hints: ["files", "comments"],
  },
  space_feed: {
    path: "/[namespace]/[space]/feed",
    surface: "activity",
    audience: { permission: "read_content" },
    frame: "shell",
    nav: "spaces",
    hints: ["feed"],
    searchName: "Feed",
  },
  space_members: {
    path: "/[namespace]/[space]/members",
    surface: "space_pages",
    audience: { permission: "read_content" },
    frame: "shell",
    nav: "spaces",
    hints: ["members"],
  },
  space_settings: {
    path: "/[namespace]/[space]/settings",
    surface: "space_settings",
    audience: "space_lead",
    frame: "shell",
    nav: "spaces",
    hints: ["spaces", "display"],
  },
  request: {
    path: "/[namespace]/[space]/requests/[key]",
    surface: "focused_view",
    audience: { permission: "read_content" },
    frame: "shell",
    hints: ["requests"],
  },
} satisfies Record<string, RouteEntry>;

/** The shared page IDs recognized by each Host. */
export type RouteId = keyof typeof sharedRoutes;

export const routes: Readonly<Record<RouteId, RouteEntry>> = sharedRoutes;

export type PageRouteEntry = Omit<RouteEntry, "surface" | "audience"> & {
  surface?: string;
  audience: Audience | { readonly permission: string };
};
export type PageRoutes = typeof routes &
  Readonly<Record<string, PageRouteEntry | undefined>>;

/** Builds page metadata without carrying handlers or host adapters to the browser. */
export function createPageRoutes(hostRoutes: readonly HostRoute[]): PageRoutes {
  const pages: Record<string, PageRouteEntry> = { ...routes };
  for (const entry of hostRoutes) {
    if ("handler" in entry) continue;
    if (Object.hasOwn(pages, entry.id))
      throw new Error(`Duplicate page route ${entry.id}.`);
    Object.defineProperty(pages, entry.id, { value: entry, enumerable: true });
  }
  return Object.freeze(pages) as PageRoutes;
}

export function pageRoute(
  id: string,
  pages: PageRoutes = routes,
): PageRouteEntry | undefined {
  return Object.hasOwn(pages, id) ? pages[id] : undefined;
}

export function isRouteId(value: string): value is RouteId {
  return Object.hasOwn(routes, value);
}

type Segment =
  | { kind: "static"; value: string }
  | { kind: "param" | "catch_all" | "optional"; name: string };

function segments(path: string): string[] {
  return path === "/" ? [] : path.slice(1).split("/");
}

function parseSegment(segment: string): Segment {
  if (segment.startsWith("[[..."))
    return { kind: "optional", name: segment.slice(5, -2) };
  if (segment.startsWith("[..."))
    return { kind: "catch_all", name: segment.slice(4, -1) };
  if (segment.startsWith("["))
    return { kind: "param", name: segment.slice(1, -1) };
  return { kind: "static", value: segment };
}

const rank = { static: 0, param: 1, catch_all: 2, optional: 3 };
type Patterns = {
  patterns: Map<string, Segment[]>;
  order: [string, Segment[]][];
};
const patternCache = new WeakMap<PageRoutes, Patterns>();

function compiled(pages: PageRoutes): Patterns {
  const cached = patternCache.get(pages);
  if (cached) return cached;
  const patterns = new Map(
    Object.entries(pages).flatMap(([id, entry]) =>
      entry ? [[id, segments(entry.path).map(parseSegment)] as const] : [],
    ),
  );
  const order = [...patterns].sort(([, a], [, b]) => {
    for (const [index, segment] of a.entries()) {
      const other = b[index];
      if (!other) return 1;
      const difference = rank[segment.kind] - rank[other.kind];
      if (difference) return difference;
    }
    return a.length - b.length;
  });
  const result = { patterns, order };
  patternCache.set(pages, result);
  return result;
}

/** Encodes each path segment and throws if a required parameter is missing. */
export function routePath(
  id: RouteId,
  params?: Readonly<Record<string, string>>,
): string;
export function routePath(
  id: string,
  params: Readonly<Record<string, string>>,
  pages: PageRoutes,
): string;
export function routePath(
  id: string,
  params: Readonly<Record<string, string>> = {},
  pages: PageRoutes = routes,
): string {
  if (!pageRoute(id, pages)) throw new Error(`Unknown page route ${id}.`);
  const values: string[] = [];
  for (const segment of compiled(pages).patterns.get(id) ?? []) {
    if (segment.kind === "static") {
      values.push(segment.value);
      continue;
    }
    const value = params[segment.name];
    if (value === undefined && segment.kind === "optional") continue;
    if (!value)
      throw new Error(`Missing route parameter ${segment.name} for ${id}.`);
    const parts = segment.kind === "param" ? [value] : value.split("/");
    values.push(...parts.map(encodeURIComponent));
  }
  return "/" + values.join("/");
}

function matchParts(
  pattern: readonly Segment[],
  parts: readonly string[],
): Record<string, string> | null {
  const params: Record<string, string> = {};
  for (const [index, segment] of pattern.entries()) {
    const part = parts[index];
    switch (segment.kind) {
      case "static":
        if (part !== segment.value) return null;
        break;
      case "param":
        if (!part) return null;
        params[segment.name] = part;
        break;
      case "catch_all":
      case "optional":
        if (part) params[segment.name] = parts.slice(index).join("/");
        else if (segment.kind === "catch_all") return null;
        return params;
    }
  }
  return pattern.length === parts.length ? params : null;
}

/** Matches a package-relative pathname and returns decoded parameters. */
type RouteMatch<Id extends string> = {
  id: Id;
  params: Readonly<Record<string, string>>;
} | null;
export function matchRoute(path: string): RouteMatch<RouteId>;
export function matchRoute(path: string, pages: PageRoutes): RouteMatch<string>;
export function matchRoute(
  path: string,
  pages: PageRoutes = routes,
): RouteMatch<string> {
  if (!path.startsWith("/") || path.includes("//") || /[?#]/u.test(path))
    return null;

  let parts: string[];
  try {
    parts = segments(path.replace(/\/$/u, "") || "/").map(decodeURIComponent);
  } catch {
    return null;
  }

  for (const [id, pattern] of compiled(pages).order) {
    if (pattern[0]?.kind === "param" && parts[0] && isReservedRoot(parts[0]))
      continue;
    const params = matchParts(pattern, parts);
    if (params) return { id, params };
  }
  return null;
}
export { relativeWebPath, samePath } from "./web-address";
