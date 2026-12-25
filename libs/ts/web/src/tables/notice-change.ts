import { formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import type { NoticeChange } from "../shell/link-notice/link-notice-view";

export function removedChange(
  t: Translate,
  locale: string,
  by: string,
  at: string,
  timeZone: string,
  now?: number,
): NoticeChange {
  return {
    kind: "removed",
    title: t("web.account.linkChange.removed"),
    detail: t("web.account.linkChange.removedBy", {
      name: by,
      date: formats(locale, timeZone).date(at, now ?? Date.now()),
    }),
  };
}

export function newerChange(
  t: Translate,
  newest: number,
  version: number,
): NoticeChange {
  return {
    kind: "version",
    title: t("web.account.linkChange.newer", { version: String(newest) }),
    detail: t("web.account.linkChange.linkIsFor", {
      version: String(version),
    }),
  };
}

export function serverChange(sentence: string): NoticeChange {
  return { kind: "server", title: sentence };
}
