import { coreRoles, type Host } from "@lorebay/web";
import { getConfig, ossAuth, ossSession } from "@lorebay/web/server";

export const host: Host = {
  brand: { name: "Lorebay" },
  // Config is read per request, never at build, so one build serves every environment.
  get bases() {
    return getConfig().bases;
  },
  session: ossSession,
  auth: ossAuth,
  roles: coreRoles,
  slots: {},
  routes: [],
};
