import { uiMessages } from "@lorebay/ui/messages";
import { createTranslator } from "use-intl/core";

import { webMessages } from "../../messages";

/** Words samples and stories in English. */
export const englishTranslator = createTranslator({
  locale: "en",
  messages: {
    brand: "Lorebay",
    ui: uiMessages("en"),
    web: webMessages("en"),
  },
  onError(error) {
    throw error;
  },
});
