import { firstDayOfWeek } from "@ui-sdk/core/date";
import type { ReactElement } from "react";
import {
  createFormatter,
  type DateTimeFormatOptions,
  type NumberFormatOptions,
} from "use-intl/core";

type DateInput = string | number | Date;

const unitLength = { minute: 60_000, hour: 3_600_000, day: 86_400_000 };
const kilobyte = 1024;
const megabyte = 1024 * kilobyte;
const gigabyte = 1024 * megabyte;
const listStyles = {
  and: { type: "conjunction" },
  or: { type: "disjunction" },
  comma: { type: "conjunction", style: "narrow" },
} as const;

const isCalendarDay = (at: DateInput) =>
  typeof at === "string" && /^\d{4}-\d{2}-\d{2}$/.test(at);

/** Whether `value` is an IANA time zone this runtime knows. */
export function isTimeZone(value: string) {
  if (!value) return false;
  try {
    new Intl.DateTimeFormat("en", { timeZone: value });
    return true;
  } catch {
    return false;
  }
}

/** The browser's current IANA time zone. */
export const browserTimeZone = () =>
  Intl.DateTimeFormat().resolvedOptions().timeZone;

/** Short UTC offset (such as `UTC−5`) and abbreviation (such as `EST`) for `zone` at `now`. */
export function timeZoneNames(
  zone: string,
  now: Date,
): { offset: string; short: string } {
  try {
    const raw =
      new Intl.DateTimeFormat("en-US", {
        timeZone: zone,
        timeZoneName: "shortOffset",
      })
        .formatToParts(now)
        .find((part) => part.type === "timeZoneName")?.value ?? "";
    const offset =
      raw === "GMT" ? "UTC+0" : raw.replace(/^GMT/u, "UTC").replace("-", "−");
    const short =
      new Intl.DateTimeFormat("en-US", {
        timeZone: zone,
        timeZoneName: "short",
      })
        .formatToParts(now)
        .find((part) => part.type === "timeZoneName")?.value ?? "";
    return { offset, short };
  } catch {
    return { offset: "", short: "" };
  }
}

function dayBoundary(at: number, timeZone: string) {
  const date = new Date(at);
  const day =
    date.getUTCFullYear() * 10_000 +
    (date.getUTCMonth() + 1) * 100 +
    date.getUTCDate();
  const format = new Intl.DateTimeFormat("sv-SE", {
    timeZone,
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
  });
  let before = at - unitLength.day;
  let after = at + unitLength.day;
  // Search by local date so the boundary also works when a clock skips midnight.
  while (after - before > 1) {
    const middle = Math.floor((before + after) / 2);
    const localDay = Number(format.format(middle).replaceAll("-", ""));
    if (localDay < day) before = middle;
    else after = middle;
  }
  return after;
}

/** The first instant of a calendar day (`YYYY-MM-DD`) in `timeZone`, including days that skip midnight. */
export function startOfDay(day: string, timeZone: string) {
  const midnight = Date.parse(day + "T00:00:00Z");
  return new Date(dayBoundary(midnight, timeZone)).toISOString();
}

/** The last millisecond of a calendar day (`YYYY-MM-DD`) in `timeZone`, as an ISO instant. */
export function endOfDay(day: string, timeZone: string) {
  const next = Date.parse(day + "T00:00:00Z") + unitLength.day;
  return new Date(dayBoundary(next, timeZone) - 1).toISOString();
}

function largestUnit(minutes: number) {
  const total = Math.max(1, Math.floor(minutes));
  if (total >= 1440) return [Math.floor(total / 1440), "day"] as const;
  if (total >= 60) return [Math.floor(total / 60), "hour"] as const;
  return [total, "minute"] as const;
}

type DateOrder = "mdy" | "dmy" | "ymd";

interface LocaleEntryMeta {
  hourCycle: "12" | "24";
  dateOrder: DateOrder;
  dayPeriods: { am: string; pm: string };
  monthNames: { long: readonly string[]; short: readonly string[] };
  weekdayNames: { long: readonly string[]; short: readonly string[] };
  relativeDays: { today: string; tomorrow: string };
}

const entryMetaCache = new Map<string, LocaleEntryMeta>();

function readEntryMeta(locale: string): LocaleEntryMeta {
  const cached = entryMetaCache.get(locale);
  if (cached) return cached;

  const timeOptions = new Intl.DateTimeFormat(locale, {
    timeStyle: "short",
  }).resolvedOptions();
  const hourCycle: "12" | "24" =
    timeOptions.hourCycle === "h11" ||
    timeOptions.hourCycle === "h12" ||
    (timeOptions.hourCycle === undefined && timeOptions.hour12 === true)
      ? "12"
      : "24";

  const orderKey = new Intl.DateTimeFormat(locale, {
    calendar: "gregory",
    year: "numeric",
    month: "numeric",
    day: "numeric",
    timeZone: "UTC",
  })
    .formatToParts(new Date(Date.UTC(2026, 10, 21)))
    .filter(
      (part) =>
        part.type === "year" || part.type === "month" || part.type === "day",
    )
    .map((part) => part.type[0])
    .join("");
  const dateOrder: DateOrder =
    orderKey === "dmy" || orderKey === "ymd" ? orderKey : "mdy";

  const periodFormat = new Intl.DateTimeFormat(locale, {
    hour: "numeric",
    minute: "2-digit",
    hour12: true,
    timeZone: "UTC",
  });
  const periodAt = (hour: number) =>
    periodFormat
      .formatToParts(Date.UTC(2026, 0, 1, hour, 0))
      .find((part) => part.type === "dayPeriod")?.value ?? "";
  const dayPeriods = { am: periodAt(9), pm: periodAt(15) };

  const monthFormat = (month: "long" | "short") => {
    const formatter = new Intl.DateTimeFormat(locale, {
      calendar: "gregory",
      month,
      timeZone: "UTC",
    });
    return Array.from({ length: 12 }, (_, index) =>
      formatter.format(Date.UTC(2026, index, 15)),
    );
  };
  const weekdayFormat = (weekday: "long" | "short") => {
    const formatter = new Intl.DateTimeFormat(locale, {
      calendar: "gregory",
      weekday,
      timeZone: "UTC",
    });
    // 2026-01-04 is a Sunday, matching JS/date-picker day indices 0..6.
    return Array.from({ length: 7 }, (_, index) =>
      formatter.format(Date.UTC(2026, 0, 4 + index)),
    );
  };

  const relative = new Intl.RelativeTimeFormat(locale, { numeric: "auto" });
  const meta: LocaleEntryMeta = {
    hourCycle,
    dateOrder,
    dayPeriods,
    monthNames: { long: monthFormat("long"), short: monthFormat("short") },
    weekdayNames: {
      long: weekdayFormat("long"),
      short: weekdayFormat("short"),
    },
    relativeDays: {
      today: relative.format(0, "day"),
      tomorrow: relative.format(1, "day"),
    },
  };
  if (entryMetaCache.size >= 50)
    entryMetaCache.delete(entryMetaCache.keys().next().value ?? "");
  entryMetaCache.set(locale, meta);
  return meta;
}

function create(tag: string, zone: string) {
  // For a tag it doesn't know, each machine would take its own language.
  const [locale = "en"] = Intl.DateTimeFormat.supportedLocalesOf([tag, "en"]);
  const english = new Intl.Locale(locale).language === "en";
  const timeZone = isTimeZone(zone) ? zone : "UTC";
  const intl = createFormatter({ locale, timeZone });
  const collator = new Intl.Collator(locale);
  const dayParts = new Intl.DateTimeFormat("en-US", {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    hourCycle: "h23",
    timeZone,
  });

  const dateTime = (at: DateInput, options: DateTimeFormatOptions) =>
    intl
      // A calendar day, YYYY-MM-DD, has no zone and prints as itself.
      .dateTime(
        new Date(at),
        isCalendarDay(at) ? { ...options, timeZone: "UTC" } : options,
      )
      // Engines disagree on the narrow spaces they print.
      .replace(/[\u2009\u202f]/g, " ");

  function isoDay(at: DateInput) {
    if (isCalendarDay(at)) return String(at);
    const parts = dayParts.formatToParts(new Date(at));
    const part = (type: Intl.DateTimeFormatPartTypes) =>
      parts.find((found) => found.type === type)?.value ?? "";
    return `${part("year")}-${part("month")}-${part("day")}`;
  }

  function isoTime(at: DateInput) {
    const parts = dayParts.formatToParts(new Date(at));
    const part = (type: Intl.DateTimeFormatPartTypes) =>
      parts.find((found) => found.type === type)?.value ?? "";
    return `${part("hour")}:${part("minute")}`;
  }

  const number = (value: number, options?: NumberFormatOptions) =>
    intl.number(value, options);

  function age(minutes: number, style?: "words") {
    const [count, unit] = largestUnit(minutes);
    if (english && !style && unit !== "minute")
      return `${String(count)} ${unit === "hour" ? "h" : "d"}`;
    return number(count, {
      style: "unit",
      unit,
      // Spelled out, a wait still reads "5 min".
      unitDisplay: style && unit !== "minute" ? "long" : "short",
      useGrouping: false,
    });
  }

  function ago(minutes: number) {
    if (minutes < 1) return intl.relativeTime(0, { now: 0, unit: "second" });
    if (english) return `${age(minutes)} ago`;
    const [count, unit] = largestUnit(minutes);
    return intl.relativeTime(-count * unitLength[unit], { now: 0, unit });
  }

  function size(bytes: number) {
    if (bytes < kilobyte) return `${String(bytes)} B`;
    // The last half unit before the next one rounds up to 1024.
    const [value, unit] =
      bytes < megabyte - kilobyte / 2
        ? [bytes / kilobyte, "KB"]
        : bytes < gigabyte - megabyte / 2
          ? [bytes / megabyte, "MB"]
          : [bytes / gigabyte, "GB"];
    const amount = Number(value.toFixed(value >= 10 ? 0 : 1));
    return `${number(amount, { useGrouping: false })} ${unit}`;
  }

  function decimalSize(bytes: number, precision?: "exact") {
    if (bytes < 1_000) return `${number(bytes, { useGrouping: false })} B`;
    const [value, unit] =
      bytes < 1_000_000
        ? [bytes / 1_000, "KB"]
        : bytes < 1_000_000_000
          ? [bytes / 1_000_000, "MB"]
          : [bytes / 1_000_000_000, "GB"];
    const decimals =
      precision === "exact"
        ? 9
        : Number.isInteger(value) || value >= 10
          ? 0
          : 1;
    return `${number(Number(value.toFixed(decimals)), { useGrouping: false, maximumFractionDigits: decimals })} ${unit}`;
  }

  function list(items: Iterable<string>, type: "dot"): string;
  function list<Value extends string | ReactElement>(
    items: Iterable<Value>,
    type: keyof typeof listStyles,
  ): Value extends string ? string : Iterable<ReactElement>;
  function list<Value extends string | ReactElement>(
    items: Iterable<Value>,
    type: keyof typeof listStyles | "dot",
  ): string | Iterable<ReactElement> {
    if (type === "dot") {
      const values = [...items].map(String);
      return english ? values.join(" · ") : intl.list(values, listStyles.comma);
    }
    return intl.list(items, listStyles[type]);
  }

  return {
    locale,
    timeZone,
    firstWeekday: firstDayOfWeek(locale),
    ...readEntryMeta(locale),
    date: (at: DateInput, now: DateInput) =>
      dateTime(at, {
        month: "short",
        day: "numeric",
        year:
          isoDay(at).slice(0, 4) === isoDay(now).slice(0, 4)
            ? undefined
            : "numeric",
      }),
    monthDay: (at: DateInput) =>
      dateTime(at, { month: "short", day: "numeric" }),
    time: (at: DateInput) => dateTime(at, { timeStyle: "short" }),
    /** Formats a local `HH:mm` clock string (such as `"19:37"`) in `locale`'s convention. */
    clockTime: (hhmm: string) => {
      const match = /^([01]?\d|2[0-3]):([0-5]\d)$/.exec(hhmm);
      if (!match) return hhmm;
      return dateTime(
        Date.UTC(2026, 0, 1, Number(match[1]), Number(match[2])),
        { timeStyle: "short", timeZone: "UTC" },
      );
    },
    dateTime,
    isoDay,
    isoTime,
    age,
    ago,
    number,
    // Matches `${Math.round(ratio * 100)}%`: Intl alone rounds 0.145 up, prints
    // "-0%" for a small negative and groups "1,000%".
    percent: (ratio: number) =>
      number((Math.round(ratio * 100) || 0) / 100, {
        style: "percent",
        useGrouping: false,
      }),
    money: (amount: number, options?: NumberFormatOptions) =>
      number(amount, { style: "currency", currency: "USD", ...options }),
    size,
    decimalSize,
    list,
    compare: (a: string, b: string) => collator.compare(a, b),
  };
}

export type Formats = ReturnType<typeof create>;

const kept = new Map<string, Formats>();

/** Prints for one reader; the same on the server and in the browser. An unknown zone prints in UTC. */
export function formats(locale: string, timeZone = "UTC"): Formats {
  const key = `${locale} ${timeZone}`;
  let made = kept.get(key);
  if (!made) {
    // A server meets many zones, and each holds about ten formatters of 26 KB.
    if (kept.size >= 50) kept.delete(kept.keys().next().value ?? "");
    kept.set(key, (made = create(locale, timeZone)));
  }
  return made;
}
