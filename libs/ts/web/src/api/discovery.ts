import { z } from "zod";

import type { Endpoint } from "./endpoint";

/** The Core surfaces a server may list as released. */
export const surfaces = [
  "mcp",
  "oauth",
  "web_api",
  "uploads",
  "api_reference",
  "cli_sign_in",
  "web",
  "sign_in",
  "sign_up",
  "recovery",
  "social_sign_in",
  "second_step",
  "sign_in_security",
  "account_deletion",
  "profile",
  "appearance",
  "single_key_shortcuts",
  "tokens",
  "webhooks",
  "notifications",
  "unsubscribe",
  "server_settings",
  "inbox",
  "feed",
  "home",
  "seen_state",
  "mutes",
  "me_tab",
  "opened_signal",
  "recent_files",
  "live",
  "presence",
  "short_links",
  "focused_view",
  "step_up",
  "namespace_page",
  "namespace_settings",
  "members",
  "audit_log",
  "admin_links",
  "my_agents",
  "agent_view",
  "agent_registry",
  "connector",
  "search_by_key",
  "search_by_name",
  "knowledge_search",
  "file_search",
  "comments",
  "pins",
  "figures",
  "target_readings",
  "returned_failed",
  "space_pages",
  "live_view",
  "overview",
  "files_page",
  "activity",
  "space_settings",
  "goal_page",
  "achievement_requests",
  "board",
  "goal_check_forms",
  "copy_done_condition",
  "goal_map",
  "goals_timeline",
  "system_sources",
  "suggestions",
  "template_suggestions",
  "space_looks",
  "space_order",
  "lenses",
  "layout_versions",
  "nudges",
  "knowledge_view",
  "library_view",
  "quick_cards",
  "canvas",
  "track_record",
  "personal_spaces",
  "previews",
  "rich_previews",
  "web_uploads",
  "trim",
] as const;

/** A release gate recognized by the shared web. */
export type Surface = (typeof surfaces)[number];

/** Validates the capabilities published by the server's wiring and settings. */
export const capabilitiesSchema = z.object({
  sign_up: z.enum(["open", "invite_only", "allowlist", "closed"]).nullable(),
  flow_modes: z.record(
    z.enum([
      "sign_up",
      "recovery",
      "email_change",
      "social_sign_in",
      "session_token",
    ]),
    z.enum(["run", "hosted"]),
  ),
  account: z.array(
    z.enum([
      "password",
      "recovery",
      "email_change",
      "email_verified",
      "second_step",
      "username_change",
    ]),
  ),
  sign_in_methods: z.object({
    password: z.boolean(),
    oidc: z.array(z.object({ id: z.string(), name: z.string() })),
    email_link: z.boolean(),
    device_code: z.boolean(),
    passkey: z.boolean().optional(),
  }),
  bot_check: z
    .object({ provider: z.string(), site_key: z.string() })
    .nullable(),
  notifier_channels: z.array(z.literal("email")),
  many_orgs: z.boolean(),
  create_org: z.boolean(),
  org_join_prompt: z.boolean(),
  limits_shown: z.boolean(),
  preview_kinds: z.array(z.enum(["pdf", "office", "page", "media", "archive"])),
  search_ranking: z.boolean(),
});

/** The capabilities shared web uses to decide what to show. */
export type Capabilities = z.infer<typeof capabilitiesSchema>;

/** Validates discovery while preserving host-specific surface names. */
export const discoverySchema = z.object({
  edition: z.string(),
  bases: z.object({
    web: z.string(),
    api: z.string(),
    mcp: z.string(),
    previews: z.string().nullable(),
  }),
  surfaces: z.array(z.string()),
  capabilities: capabilitiesSchema,
  extensions: z.array(z.unknown()),
  commands: z.array(z.unknown()),
});

/** The public discovery answer shared by signed-in and signed-out callers. */
export type Discovery = z.infer<typeof discoverySchema>;

/** Keeps only release gates the shared web recognizes. */
export function releasedSurfaces(
  discovery: Pick<Discovery, "surfaces">,
): ReadonlySet<Surface> {
  const listed = new Set(discovery.surfaces);
  return new Set(surfaces.filter((surface) => listed.has(surface)));
}

export const getDiscovery = {
  method: "GET",
  path: "/v1/discovery",
  input: z.object({}),
  answer: discoverySchema,
  surface: "web_api",
  caller: "none",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;
