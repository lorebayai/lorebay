import type { Translate } from "@lorebay/ui/messages";

export function fileAttribution(t: Translate, name: string | undefined) {
  return name
    ? t("web.fileAttribution.addedBy", { name: `\u2068${name}\u2069` })
    : undefined;
}
