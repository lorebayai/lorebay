import "server-only";

import { host } from "@host";
import { cache } from "react";
import { getLocale } from "next-intl/server";

import {
  matchRoute,
  pageRoute,
  relativeWebPath,
  routePath,
  type PageRoutes,
} from "../routes";
import { settingsRouteScope } from "../routes/settings";
import { navigationTarget } from "../routes/web-address";
import { namespacedHref, routeIsVisible } from "../shell/route-navigation";
import type { SettingsLayoutData } from "../shell/settings-section";
import { slotContext, type NavEntry } from "../slots";
import { requestAddress, webAddress } from "./address";
import { readDiscovery } from "./discovery";
import { gate } from "./gate";
import { pageNamespace, type PageNamespace } from "./namespace";
import { readPageRoutes } from "./page-routes";

const builtInNamespaceSections = [
  "members",
  "audit_log",
  "agent_registry",
] as const;

/** Returns the first visible settings address for `namespace`, or null when none are offered. */
export function namespaceSettingsStart(
  navigation: {
    released: ReadonlySet<string>;
    restrictedTo?: readonly string[] | null;
    pageRoutes?: PageRoutes;
  },
  namespace: Pick<PageNamespace, "kind" | "slug" | "permissions">,
  entries: readonly NavEntry[],
): string | null {
  if (namespace.kind === "org") {
    const pages = navigation.pageRoutes ?? readPageRoutes();
    const checked = { ...navigation, pageRoutes: pages };
    for (const id of builtInNamespaceSections) {
      const entry = pageRoute(id, pages);
      if (
        entry &&
        routeIsVisible(checked, id) &&
        (typeof entry.audience !== "object" ||
          namespace.permissions.has(entry.audience.permission))
      ) {
        return webAddress(
          host.bases,
          routePath(id, { namespace: namespace.slug }),
        ).href;
      }
    }
  }
  for (const entry of entries) {
    const target = navigationTarget(host.bases.web, entry.href, host.bases.web);
    if (target)
      return namespacedHref(
        host.bases.web,
        target.href,
        namespace.slug,
        navigation.pageRoutes ?? readPageRoutes(),
      );
  }
  return null;
}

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
    const namespace = await pageNamespace();
    return {
      scope,
      settingsNamespace: namespace,
      settingsNavItems:
        host.slots.settingsNavItems?.(
          slotContext(
            discovery,
            scope === "namespace" ? namespace : null,
            null,
            await getLocale(),
          ),
        ) ?? [],
    };
  },
);
