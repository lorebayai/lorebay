import type { Host } from "@lorebay/web";
import {
  coreRoles,
  getConfig,
  namespaceExportNavItems,
  namespaceExportRoute,
  ossAuth,
  ossSession,
} from "@lorebay/web/server";

export const host: Host = {
  brand: { name: "Lorebay" },
  // Config is read per request, never at build, so one build serves every environment.
  get bases() {
    return getConfig().bases;
  },
  session: ossSession,
  auth: ossAuth,
  roles: coreRoles,
  slots: {
    settingsNavItems: (ctx) =>
      namespaceExportNavItems(ctx, getConfig().bases.web),
  },
  routes: [namespaceExportRoute],
};
