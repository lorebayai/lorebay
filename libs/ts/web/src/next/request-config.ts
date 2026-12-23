import { host } from "@host";
import { uiMessages } from "@lorebay/ui/messages";
import { headers } from "next/headers";
import { getRequestConfig } from "next-intl/server";

import { webMessages } from "../../messages";
import { getConfig } from "../server/config";
import { offeredLocales } from "../server/locale";
import { requestLocale } from "../server/request-locale";
import { noMessage, reportMessageError } from "./message-fallbacks";

export default getRequestConfig(async () => {
  const picked = await requestLocale(await headers());
  const offered = offeredLocales(host.locales, getConfig().localeFixture);
  const locale = picked && offered.includes(picked) ? picked : "en";
  return {
    locale,
    messages: {
      ...(await host.messages?.(locale)),
      brand: host.brand.name,
      ui: uiMessages(locale),
      web: webMessages(locale),
    },
    onError: reportMessageError,
    getMessageFallback: noMessage,
  };
});
