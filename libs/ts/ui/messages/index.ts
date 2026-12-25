import type { useTranslations } from "use-intl";

import en from "./en";
import qaa from "./qaa";

declare global {
  interface LorebayMessages {
    brand: string;
    ui: typeof en;
  }
}

declare module "use-intl" {
  interface AppConfig {
    Messages: LorebayMessages;
  }
}

/** The translator over every catalog, as word functions take it. */
export type Translate = ReturnType<typeof useTranslations<never>>;

/** Lays `messages` over `english`, so that a message one lacks reads in English. */
export function withEnglish<T extends object>(english: T, messages: object): T {
  const merged = Object.entries(messages).map(([key, value]) => {
    const source = (english as Record<string, unknown>)[key];
    return [
      key,
      typeof value === "object" && typeof source === "object"
        ? withEnglish(source as object, value as object)
        : (value as unknown),
    ] as const;
  });
  return { ...english, ...Object.fromEntries(merged) };
}

const catalogs: Record<string, typeof en> = { en, qaa: withEnglish(en, qaa) };

/** The library's messages in `locale`, or English where it has no catalog. */
export const uiMessages = (locale: string): typeof en =>
  (Object.hasOwn(catalogs, locale) ? catalogs[locale] : undefined) ?? en;

/** Every leaf of a catalog as a dotted key, in one pass over that catalog. */
export type LeafMessageKey<T, Prefix extends string> = {
  [K in keyof T & string]: T[K] extends string
    ? `${Prefix}.${K}`
    : LeafMessageKey<T[K], `${Prefix}.${K}`>;
}[keyof T & string];

/** A key of the library's own catalog. */
export type UiMessageKey = LeafMessageKey<typeof en, "ui">;
