import "server-only";

import { host } from "@host";

import { webMessages } from "../../messages";

/** Each named page's name in `locale`: Core's from the catalog, the Host's from its routes. */
export function readPageNames(locale: string): Record<string, string> {
  return {
    ...webMessages(locale).shell.pageNames,
    ...Object.fromEntries(
      host.routes.flatMap((entry) =>
        "handler" in entry || !entry.searchName
          ? []
          : [[entry.id, entry.searchName(locale)]],
      ),
    ),
  };
}
