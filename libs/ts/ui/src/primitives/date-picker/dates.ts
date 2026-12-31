import {
  addDays,
  dateParts,
  isoDate,
  startOfMonth,
  weekday,
  type ISODate,
} from "@ui-sdk/core/date";

import type { Translate } from "../../../messages";
import { foldLetters, formats, type Formats } from "../../format";

const englishWeekdays = [
  "sunday",
  "monday",
  "tuesday",
  "wednesday",
  "thursday",
  "friday",
  "saturday",
];
const englishMonths = [
  "january",
  "february",
  "march",
  "april",
  "may",
  "june",
  "july",
  "august",
  "september",
  "october",
  "november",
  "december",
];
const cjkWeekdays: Readonly<Record<string, number>> = {
  日: 0,
  天: 0,
  一: 1,
  二: 2,
  三: 3,
  四: 4,
  五: 5,
  六: 6,
};

export function shortDate(locale: string, date: ISODate, today: ISODate) {
  return formats(locale).date(date, today);
}

export function fullDate(locale: string, date: ISODate) {
  return formats(locale).dateTime(date, {
    month: "short",
    day: "numeric",
    year: "numeric",
  });
}

function nextWeekday(today: ISODate, target: number) {
  return addDays(today, ((target - weekday(today) + 6) % 7) + 1);
}

export function deadlinePresets(t: Translate, today: ISODate) {
  return [
    ["today", t("ui.primitives.datePicker.today"), today],
    ["tomorrow", t("ui.primitives.datePicker.tomorrow"), addDays(today, 1)],
    [
      "next-monday",
      t("ui.primitives.datePicker.nextMonday"),
      nextWeekday(today, 1),
    ],
    [
      "in-two-weeks",
      t("ui.primitives.datePicker.inTwoWeeks"),
      addDays(today, 14),
    ],
  ] as const;
}

export function deadlineWord(
  t: Translate,
  locale: string,
  date: ISODate,
  today: ISODate,
  showYear = false,
) {
  const preset = deadlinePresets(t, today)
    .slice(0, 3)
    .find(([, , day]) => date === day);
  if (preset) return preset[1];
  return formats(locale).dateTime(date, {
    weekday: "short",
    month: "short",
    day: "numeric",
    year:
      showYear || date.slice(0, 4) !== today.slice(0, 4)
        ? "numeric"
        : undefined,
  });
}

export function deadlineLabel(
  t: Translate,
  locale: string,
  date: ISODate | null,
  today: ISODate,
) {
  if (!date) return t("ui.primitives.datePicker.addDeadline");
  if (date === today) return t("ui.primitives.datePicker.dueToday");
  if (date === addDays(today, 1))
    return t("ui.primitives.datePicker.dueTomorrow");
  return t("ui.primitives.datePicker.dueDate", {
    date: shortDate(locale, date, today),
  });
}

type ParsedDate =
  | { status: "valid"; date: ISODate }
  | {
      status: "empty" | "invalid" | "past" | "future";
    };

const stripDot = (value: string) => foldLetters(value).replace(/\.+$/u, "");

function matchMonthIn(
  clean: string,
  names: { long: readonly string[]; short: readonly string[] },
) {
  const long = names.long.map(stripDot);
  const short = names.short.map(stripDot);
  const exact = long.findIndex((name) => name === clean);
  if (exact >= 0) return exact + 1;
  const exactShort = short.findIndex((name) => name === clean);
  if (exactShort >= 0) return exactShort + 1;
  if (clean.length < 3) return 0;
  const prefix = long.findIndex((name) => name.startsWith(clean));
  if (prefix >= 0) return prefix + 1;
  return short.findIndex((name) => name.startsWith(clean)) + 1;
}

function monthNumber(token: string, meta: Formats) {
  const clean = token.replace(/\.+$/u, "");
  if (!clean) return 0;
  const localized = matchMonthIn(clean, meta.monthNames);
  if (localized > 0) return localized;
  if (meta.locale.startsWith("en") || clean.length < 3) return 0;
  return englishMonths.findIndex((month) => month.startsWith(clean)) + 1;
}

function matchWeekdayIn(
  clean: string,
  names: { long: readonly string[]; short: readonly string[] },
) {
  const long = names.long.map(stripDot);
  const short = names.short.map(stripDot);
  const exact = long.findIndex((name) => name === clean);
  if (exact >= 0) return exact;
  const exactShort = short.findIndex((name) => name === clean);
  if (exactShort >= 0) return exactShort;
  if (clean.length < 3) return -1;
  const prefix = long.findIndex((name) => name.startsWith(clean));
  if (prefix >= 0) return prefix;
  return short.findIndex((name) => name.startsWith(clean));
}

function weekdayNumber(token: string, meta: Formats) {
  const clean = token.replace(/\.+$/u, "");
  if (!clean) return -1;
  const localized = matchWeekdayIn(clean, meta.weekdayNames);
  if (localized >= 0) return localized;
  if (meta.locale.startsWith("en") || clean.length < 3) return -1;
  return englishWeekdays.findIndex((day) => day.startsWith(clean));
}

function absoluteParts(text: string, meta: Formats) {
  const iso = /^(\d{4})-(\d{1,2})-(\d{1,2})$/u.exec(text);
  if (iso)
    return { year: Number(iso[1]), month: Number(iso[2]), day: Number(iso[3]) };

  const cjkFull =
    /^(\d{4})年(\d{1,2})月(\d{1,2})日?(?:\s*(?:周|星期)[一二三四五六日天])?$/u.exec(
      text,
    );
  if (cjkFull) {
    return {
      year: Number(cjkFull[1]),
      month: Number(cjkFull[2]),
      day: Number(cjkFull[3]),
    };
  }

  const cjkShort =
    /^(\d{1,2})月(\d{1,2})日?(?:\s*(?:周|星期)[一二三四五六日天])?$/u.exec(
      text,
    );
  if (cjkShort) {
    return {
      year: undefined,
      month: Number(cjkShort[1]),
      day: Number(cjkShort[2]),
    };
  }

  const yearFirst = /^(\d{4})[/.](\d{1,2})[/.](\d{1,2})$/u.exec(text);
  if (yearFirst) {
    return {
      year: Number(yearFirst[1]),
      month: Number(yearFirst[2]),
      day: Number(yearFirst[3]),
    };
  }

  const threePart = /^(\d{1,2})[/.](\d{1,2})[/.](\d{4})$/u.exec(text);
  if (threePart) {
    const dmy = meta.dateOrder === "dmy";
    return {
      year: threePart[3],
      month: Number(dmy ? threePart[2] : threePart[1]),
      day: Number(dmy ? threePart[1] : threePart[2]),
    };
  }

  const twoPart = /^(\d{1,2})[/.](\d{1,2})$/u.exec(text);
  if (twoPart) {
    const dmy = meta.dateOrder === "dmy";
    return {
      year: undefined,
      month: Number(dmy ? twoPart[2] : twoPart[1]),
      day: Number(dmy ? twoPart[1] : twoPart[2]),
    };
  }

  const space = text.indexOf(" ");
  const withoutWeekday =
    space > 0 && weekdayNumber(text.slice(0, space), meta) >= 0
      ? text.slice(space + 1)
      : text;

  const monthFirst = /^([\p{L}\p{M}\p{N}.]+) (\d{1,2})\.?(?: (\d{4}))?$/u.exec(
    withoutWeekday,
  );
  if (monthFirst?.[1]) {
    const month = monthNumber(monthFirst[1], meta);
    if (month > 0) {
      return {
        year: monthFirst[3],
        month,
        day: Number(monthFirst[2]),
      };
    }
  }

  const dayFirst = /^(\d{1,2})\.? ([\p{L}\p{M}\p{N}.]+)(?: (\d{4}))?$/u.exec(
    withoutWeekday,
  );
  if (dayFirst?.[2]) {
    const month = monthNumber(dayFirst[2], meta);
    if (month > 0) {
      return {
        year: dayFirst[3],
        month,
        day: Number(dayFirst[1]),
      };
    }
  }
}

function relativeDate(text: string, today: ISODate, meta: Formats) {
  const todayWord = foldLetters(meta.relativeDays.today);
  const tomorrowWord = foldLetters(meta.relativeDays.tomorrow);
  if (
    text === todayWord ||
    text === "今天" ||
    (text.length >= 3 && "today".startsWith(text))
  ) {
    return today;
  }
  if (
    text === tomorrowWord ||
    text === "明天" ||
    (text.length >= 3 && "tomorrow".startsWith(text)) ||
    text === "tmr"
  ) {
    return addDays(today, 1);
  }

  const cjkWeekday = /^(?:下)?(?:周|星期)([一二三四五六日天])$/u.exec(text);
  if (cjkWeekday?.[1]) {
    const target = cjkWeekdays[cjkWeekday[1]];
    if (target !== undefined) return nextWeekday(today, target);
  }

  const cjkRelative = /^(\d{1,3})\s*(天|周)后$/u.exec(text);
  if (cjkRelative?.[2]) {
    return addDays(
      today,
      Number(cjkRelative[1]) * (cjkRelative[2] === "周" ? 7 : 1),
    );
  }

  const withoutNext = text.startsWith("next ") ? text.slice(5) : text;
  const target = weekdayNumber(withoutNext, meta);
  if (target >= 0) return nextWeekday(today, target);

  const relative = /^in (\d{1,3}) (days?|weeks?)$/u.exec(text);
  if (relative?.[2]) {
    return addDays(
      today,
      Number(relative[1]) * (relative[2].startsWith("w") ? 7 : 1),
    );
  }
}

export function parseDateText(
  input: string,
  today: ISODate,
  mode: "deadline" | "range" | "review",
  locale: string,
): ParsedDate {
  const text = foldLetters(input)
    .replace(/[,\s]+/gu, " ")
    .trim();
  if (!text) return { status: "empty" };

  const meta = formats(locale);
  if (mode === "deadline" || mode === "review") {
    const relative = relativeDate(text, today, meta);
    if (relative) return { status: "valid", date: relative };
  }

  const parts = absoluteParts(text, meta);
  const todayParts = dateParts(today);
  if (!parts || !todayParts) return { status: "invalid" };

  const year = Number(parts.year ?? todayParts.year);
  let date = isoDate(year, parts.month, parts.day);
  if (mode !== "range" && !parts.year && date && date < today) {
    date = isoDate(year + 1, parts.month, parts.day);
  }
  if (!date) return { status: "invalid" };
  if (mode === "deadline" && date < today) return { status: "past" };
  if (mode === "range" && date > today) return { status: "future" };
  return { status: "valid", date };
}

export type DateRangePreset =
  "last-7-days" | "last-30-days" | "last-90-days" | "this-month" | "all-time";
export interface DateRangeValue {
  /** Inclusive start, or null for an export with no lower bound. */
  from: ISODate | null;
  /** Inclusive end. */
  to: ISODate;
  preset?: DateRangePreset;
}

/** The first day of a preset range, or null for one with no lower bound. */
export function rangeStart(preset: DateRangePreset, today: ISODate) {
  switch (preset) {
    case "last-7-days":
      return addDays(today, -6);
    case "last-30-days":
      return addDays(today, -29);
    case "last-90-days":
      return addDays(today, -89);
    case "this-month":
      return startOfMonth(today);
    case "all-time":
      return null;
  }
}

export function rangePresets(t: Translate, today: ISODate) {
  return (
    [
      ["last-7-days", t("ui.primitives.dateRangePicker.last7Days")],
      ["last-30-days", t("ui.primitives.dateRangePicker.last30Days")],
      ["last-90-days", t("ui.primitives.dateRangePicker.last90Days")],
      ["this-month", t("ui.primitives.dateRangePicker.thisMonth")],
      ["all-time", t("ui.primitives.dateRangePicker.allTime")],
    ] as const
  ).map(([key, label]) => [key, label, rangeStart(key, today)] as const);
}

export function rangeLabel(
  t: Translate,
  locale: string,
  range: DateRangeValue,
  today: ISODate,
) {
  const preset = rangePresets(t, today).find(([key]) => key === range.preset);
  if (preset) return preset[1];
  const end = shortDate(locale, range.to, today);
  return range.from
    ? t("ui.primitives.dateRangePicker.range", {
        from: shortDate(locale, range.from, today),
        to: end,
      })
    : t("ui.primitives.dateRangePicker.through", { end });
}
