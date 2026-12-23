import { createTranslator } from "use-intl/core";

import { uiMessages } from "../../../messages";

/** Words stories and samples in English. */
export const englishTranslator = createTranslator({
  locale: "en",
  messages: { brand: "Lorebay", ui: uiMessages("en") },
  onError(error) {
    throw error;
  },
});
