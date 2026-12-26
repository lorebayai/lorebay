import type { Translate } from "@lorebay/ui/messages";

export function keepTogether(text: string) {
  return text
    .replaceAll(" · ", " · ")
    .replaceAll(" → ", " → ")
    .replace(/(?<!\p{L})(\p{Lu}\p{Ll}{2}) (\d{1,2})\b/gu, "$1 $2")
    .replace(/(\d) (?=(?:d|h|ms|s|checks?)\b)/gu, "$1 ");
}

export function spaceAddressMessages(t: Translate, organization: string) {
  const org = `\u2068${organization}\u2069`;
  return {
    reserved: t("web.spaces.address.reserved", { organization: org }),
    invalid: t("web.spaces.address.invalid"),
    taken: (suggestion: string) =>
      t("web.spaces.address.taken", { organization: org, suggestion }),
  };
}
