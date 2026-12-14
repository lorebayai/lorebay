import type { NoticeChange } from "../shell/link-notice/link-notice-view";

function yearIn(date: Date, timeZone: string): string {
  return new Intl.DateTimeFormat("en-US", { year: "numeric", timeZone }).format(
    date,
  );
}

/** Formats a date as "Nov 19", with the year only outside the current one, in the reader's zone. */
export function noticeDate(
  iso: string,
  timeZone: string,
  now = Date.now(),
): string {
  const date = new Date(iso);
  return new Intl.DateTimeFormat("en-US", {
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
  by: string,
  at: string,
  timeZone: string,
  now?: number,
): NoticeChange {
  return {
    kind: "removed",
    title: "Removed.",
    detail: `It was removed by ${by} · ${noticeDate(at, timeZone, now)}. Its History stays at this address.`,
  };
}

export function newerChange(newest: number, version: number): NoticeChange {
  return {
    kind: "version",
    title: `v${String(newest)} is newer.`,
    detail: `This link is for v${String(version)}.`,
  };
}

export function serverChange(sentence: string): NoticeChange {
  return { kind: "server", title: sentence };
}
