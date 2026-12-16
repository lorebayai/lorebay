import "server-only";

import { host } from "@host";
import { cache } from "react";
import { matchRoute, pageRoute, relativeWebPath } from "../routes";
import { settingsRouteScope } from "../routes/settings";
import type { SettingsLayoutData } from "../shell/settings-section";
import { slotContext } from "../slots";
import { requestAddress } from "./address";
import { readDiscovery } from "./discovery";
import { gate } from "./gate";
import { pageNamespace } from "./namespace";
import { readPageRoutes } from "./page-routes";

export const readSettingsLayout = cache(
  async (
    scope: "person" | "namespace",
  ): Promise<SettingsLayoutData | undefined> => {
    const address = new URL(await requestAddress(), host.bases.web);
    const pages = readPageRoutes();
    const match = matchRoute(
      relativeWebPath(host.bases.web, address.pathname),
      pages,
    );
    if (!match || settingsRouteScope(pageRoute(match.id, pages)) !== scope)
      return;
    const access = await gate(match.id);
    if (!access.viewer) return;
    const discovery = await readDiscovery();
    const namespace = scope === "namespace" ? await pageNamespace() : null;
    return {
      scope,
      settingsNamespace: namespace ?? undefined,
      settingsNavItems:
        host.slots.settingsNavItems?.(
          slotContext(discovery, namespace, null),
        ) ?? [],
    };
  },
);
