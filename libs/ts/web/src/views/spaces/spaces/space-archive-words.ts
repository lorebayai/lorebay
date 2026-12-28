import type { Translate } from "@lorebay/ui/messages";

export function archiveEffect(t: Translate) {
  return t("web.spaces.archiveBanner.effect", {
    restoreEffect: t("web.spaces.archiveBanner.restoreEffect"),
  });
}

export function restoredSpaceWords(t: Translate, name: string) {
  return t("web.spaces.namespace.restored", {
    name: `\u2068${name}\u2069`,
    restoreEffect: t("web.spaces.archiveBanner.restoreEffect"),
  });
}
