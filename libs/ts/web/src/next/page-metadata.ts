import type { Metadata } from "next";
import { getLocale } from "next-intl/server";

import { webMessages } from "../../messages";
import type shell from "../../messages/en/shell.json";

export type PageTitleKey = keyof (typeof shell)["pageTitles"];

export function pageTitleMetadata(key: PageTitleKey): () => Promise<Metadata> {
  return async () => {
    const locale = await getLocale();
    return { title: webMessages(locale).shell.pageTitles[key] };
  };
}
