import type { Translate } from "../../../messages";

export function joinNames(t: Translate, names: readonly string[]) {
  const last = names.at(-1) ?? "";
  if (names.length < 2) return last;
  const first = names.slice(0, -1).join(t("ui.shared.joinNames.separator"));
  return t("ui.shared.joinNames.pair", { first, last });
}
