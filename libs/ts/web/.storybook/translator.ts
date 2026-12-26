import { uiMessages } from "@lorebay/ui/messages";
import { createTranslator } from "use-intl/core";
import { storyLocale } from "../../ui/.storybook/locale";
import { pseudoLocale, pseudoMessages } from "../../ui/.storybook/pseudo";
import { webMessages } from "../messages";

export function storyTranslator(globals: Record<string, unknown>) {
  const locale = storyLocale(globals);
  const messages = {
    brand: "Lorebay",
    ui: uiMessages(locale),
    web: webMessages(locale),
  };
  return createTranslator({
    locale,
    messages: locale === pseudoLocale ? pseudoMessages(messages) : messages,
    onError(error) {
      throw error;
    },
  });
}
