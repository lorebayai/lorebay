import "server-only";

import { uiMessages } from "@lorebay/ui/messages";
import { createTranslator } from "use-intl/core";

import { webMessages } from "../../messages";
import { coreRoleList } from "../core-roles";

/** The two Core org roles worded in `locale`, for a Host's `roles`. */
export function coreRoles(locale: string) {
  return coreRoleList(
    createTranslator({
      locale,
      messages: { brand: "", ui: uiMessages(locale), web: webMessages(locale) },
    }),
  );
}
