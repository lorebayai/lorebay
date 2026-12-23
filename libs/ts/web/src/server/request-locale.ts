import "server-only";

import { languageHeader } from "./address";

/** The language the proxy picked for the request these headers belong to. */
export function requestLocale(source: Headers): Promise<string | undefined> {
  return Promise.resolve(source.get(languageHeader) ?? undefined);
}
