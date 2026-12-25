import { withEnglish, type LeafMessageKey } from "@lorebay/ui/messages";

import en from "./en";
import qaa from "./qaa";

declare global {
  interface LorebayMessages {
    web: typeof en;
  }
}

const catalogs: Record<string, typeof en> = { en, qaa: withEnglish(en, qaa) };

/** The web package's messages in `locale`, or English where it has no catalog. */
export const webMessages = (locale: string): typeof en =>
  (Object.hasOwn(catalogs, locale) ? catalogs[locale] : undefined) ?? en;

/** A key of the web package's own catalog. */
export type WebMessageKey = LeafMessageKey<typeof en, "web">;
