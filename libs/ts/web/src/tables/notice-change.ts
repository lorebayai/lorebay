import type { Translate } from "@lorebay/ui/messages";
import type { NoticeChange } from "../shell/link-notice/link-notice-view";

function yearIn(date: Date, timeZone: string): string {
  return new Intl.DateTimeFormat("en-US", { year: "numeric", timeZone }).format(
    date,
  );
}

/** Formats a date as "Nov 19", with the year only outside the current one, in the reader's zone. */
export function noticeDate(
  locale: string,
  iso: string,
  timeZone: string,
  now = Date.now(),
): string {
  const date = new Date(iso);
  return new Intl.DateTimeFormat([locale, "en"], {
    month: "short",
    day: "numeric",
    year:
      yearIn(date, timeZone) === yearIn(new Date(now), timeZone)
        ? undefined
        : "numeric",
    timeZone,
  }).format(date);
}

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
      date: noticeDate(locale, at, timeZone, now),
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
