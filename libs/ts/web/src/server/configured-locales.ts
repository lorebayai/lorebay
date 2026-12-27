import "server-only";

import { host } from "@host";

import { getConfig } from "./config";
import { offeredLocales } from "./locale";

export function configuredLocales() {
  return offeredLocales(host.locales, getConfig().localeFixture);
}
