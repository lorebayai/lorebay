import { host } from "@host";
import { uiMessages, withEnglish } from "@lorebay/ui/messages";
import { headers } from "next/headers";
import { getRequestConfig } from "next-intl/server";

import { webMessages } from "../../messages";
import { getConfig } from "../server/config";
import { offeredLocales } from "../server/locale";
import { requestLocale } from "../server/request-locale";
import { currentRequest } from "../server/request-scope";
import { noMessage, reportMessageError } from "./message-fallbacks";

const ownKeys = ["brand", "ui", "web"];

/** The Host's messages in `locale`, with English for whatever it lacks or fails to load. */
async function hostMessages(locale: string): Promise<object> {
  const english = (await host.messages?.("en")) ?? {};
  let messages = english;
  if (locale !== "en")
    try {
      messages = withEnglish(english, (await host.messages?.(locale)) ?? {});
    } catch (error) {
      console.error(error);
    }
  const taken = ownKeys.filter((key) => Object.hasOwn(messages, key));
  if (taken.length)
    throw new Error(
      `Host.messages uses ${taken.join(", ")}, which the shared web keeps for its own messages.`,
    );
  return messages;
}

export default getRequestConfig(async () => {
  const picked = await requestLocale(
    currentRequest()?.headers ?? (await headers()),
  );
  const offered = offeredLocales(host.locales, getConfig().localeFixture);
  const locale = picked && offered.includes(picked) ? picked : "en";
  return {
    locale,
    timeZone: "UTC",
    messages: {
      ...(await hostMessages(locale)),
      brand: host.brand.name,
      ui: uiMessages(locale),
      web: webMessages(locale),
    },
    onError: reportMessageError,
    getMessageFallback: noMessage,
  };
});
