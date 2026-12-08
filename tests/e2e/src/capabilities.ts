import type { Capabilities, Discovery } from "@lorebay/web/api";

type FlowModes = Capabilities["flow_modes"];

const methods = ["password", "email_link", "device_code", "passkey"] as const;
const flags = [
  "many_orgs",
  "create_org",
  "org_join_prompt",
  "limits_shown",
  "search_ranking",
] as const;

/** A released surface or a capability, named by its place in discovery. */
export type Capability =
  | `surface.${string}`
  | "sign_up"
  | `sign_up.${NonNullable<Capabilities["sign_up"]>}`
  | `account.${Capabilities["account"][number]}`
  | `sign_in_methods.${(typeof methods)[number] | "oidc"}`
  | `flow_modes.${keyof FlowModes}.${NonNullable<FlowModes[keyof FlowModes]>}`
  | `notifier_channels.${Capabilities["notifier_channels"][number]}`
  | `preview_kinds.${Capabilities["preview_kinds"][number]}`
  | (typeof flags)[number]
  | "bot_check";

/** Names every surface and capability the discovery answer lists. */
export function listedCapabilities({
  surfaces,
  capabilities,
}: Discovery): ReadonlySet<string> {
  const listed = [
    ...surfaces.map((surface) => `surface.${surface}`),
    ...capabilities.account.map((item) => `account.${item}`),
    ...Object.entries(capabilities.flow_modes).flatMap(([flow, mode]) =>
      mode === null ? [] : [`flow_modes.${flow}.${mode}`],
    ),
    ...methods
      .filter((method) => capabilities.sign_in_methods[method] === true)
      .map((method) => `sign_in_methods.${method}`),
    ...capabilities.notifier_channels.map(
      (channel) => `notifier_channels.${channel}`,
    ),
    ...capabilities.preview_kinds.map((kind) => `preview_kinds.${kind}`),
    ...flags.filter((flag) => capabilities[flag]),
  ];
  if (capabilities.sign_up) listed.push(`sign_up.${capabilities.sign_up}`);
  if (capabilities.sign_up && capabilities.sign_up !== "closed") {
    listed.push("sign_up");
  }
  if (capabilities.sign_in_methods.oidc.length > 0) {
    listed.push("sign_in_methods.oidc");
  }
  if (capabilities.bot_check) listed.push("bot_check");
  return new Set(listed);
}
