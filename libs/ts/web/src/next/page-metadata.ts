import type { Metadata } from "next";
import { getTranslations } from "next-intl/server";
import type shell from "../../messages/en/shell.json";

export type PageNameKey = keyof (typeof shell)["pageNames"];

export function pageTitleMetadata(
  key: `web.shell.pageNames.${PageNameKey}`,
): () => Promise<Metadata> {
  return async () => {
    const t = await getTranslations();
    return { title: t(key) };
  };
}
