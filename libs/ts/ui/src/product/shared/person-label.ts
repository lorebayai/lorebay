import type { Translate } from "../../../messages";

/** Formats a person's display name, marking a former organization member once. */
export function personLabel(
  t: Translate,
  person: { name: string; former?: boolean },
): string {
  return person.former
    ? t("ui.shared.person.formerName", { name: `\u2068${person.name}\u2069` })
    : person.name;
}
