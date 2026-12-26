import "server-only";

import { uiMessages } from "@lorebay/ui/messages";
import { createTranslator } from "use-intl/core";

import { webMessages } from "../../messages";
import type { HostContext, HostPageRoute } from "../host";
import type { NavEntry } from "../slots";
import { webAddress } from "./address";

export const namespaceExportRoute: HostPageRoute = {
  id: "org_export",
  path: "/[namespace]/settings/export",
  surface: "namespace_settings",
  audience: { permission: "export_org" },
  frame: "shell",
  hints: [],
};

export function namespaceExportNavItems(
  ctx: HostContext,
  webBase: string,
): readonly NavEntry[] {
  if (
    ctx.namespace?.kind !== "org" ||
    !ctx.namespace.permissions.has("export_org") ||
    !ctx.surfaces.has("namespace_settings")
  ) {
    return [];
  }
  const t = createTranslator({
    locale: ctx.locale,
    messages: {
      brand: "",
      ui: uiMessages(ctx.locale),
      web: webMessages(ctx.locale),
    },
  });
  return [
    {
      id: "org_export",
      label: t("web.dataExport.page.title"),
      href: webAddress(
        { web: webBase, api: webBase, mcp: webBase },
        `/${encodeURIComponent(ctx.namespace.slug)}/settings/export`,
      ).href,
    },
  ];
}
