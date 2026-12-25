import type { Translate } from "@lorebay/ui/messages";
import type { FileCopy } from "./file-record";

const stateKeys = {
  declined: "web.files.workState.declined",
  canceled: "web.files.workState.canceled",
  draft: "web.files.workState.draft",
  final: "web.files.workState.final",
  superseded: "web.files.workState.superseded",
} as const;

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

/** The catalog words for any file version state code. */
export function fileStateLabel(
  t: Translate,
  state: NonNullable<FileCopy["state"]>,
): string {
  return t(stateKeys[state]);
}
