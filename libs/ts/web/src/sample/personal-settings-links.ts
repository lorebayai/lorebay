import { routePath } from "../routes";
export const personalSettingsLinks = {
  settings: routePath("settings"),
  profile: routePath("settings_profile"),
  security: routePath("settings_security"),
  sessions: routePath("settings_security") + "#sessions",
  notifications: routePath("settings_notifications"),
  appearance: routePath("settings_appearance"),
  tokens: routePath("settings_tokens"),
  webhooks: routePath("settings_webhooks"),
  api: routePath("api_reference"),
  home: routePath("home"),
  feed: routePath("feed"),
  agents: routePath("my_agents"),
  inbox: routePath("inbox"),
};

export function organizationSettingsLinks(namespace: string) {
  return {
    settings: routePath("namespace_settings", { namespace }),
    members: routePath("members", { namespace }),
    agents: routePath("agent_registry", { namespace }),
    audit: routePath("audit_log", { namespace }),
  };
}

export function profileExportHref() {
  return routePath("settings_export");
}

export function personalNamespaceSettingsLinks(namespace: string) {
  return {
    settings: routePath("namespace_settings", { namespace }),
    exportSpaces: profileExportHref(),
  };
}
