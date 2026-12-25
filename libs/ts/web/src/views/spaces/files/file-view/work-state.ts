import type { Translate } from "@lorebay/ui/messages";
import type { FileCopy } from "./file-record";

/** The words for a file whose work was declined or canceled, or nothing for any other state. */
export function workState(
  t: Translate,
  state: FileCopy["state"],
  title = false,
): string | undefined {
  if (state === "declined")
    return title
      ? t("web.files.workState.declinedTitle")
      : t("web.files.workState.declined");
  if (state === "canceled")
    return title
      ? t("web.files.workState.canceledTitle")
      : t("web.files.workState.canceled");
  return undefined;
}
