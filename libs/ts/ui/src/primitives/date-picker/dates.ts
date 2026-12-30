import {
  addDays,
  dateParts,
  isoDate,
  monthNames,
  startOfMonth,
  weekday,
  type ISODate,
} from "@ui-sdk/core/date";

import type { Translate } from "../../../messages";
import { formats } from "../../format";

const months = monthNames("en-US");
const weekdayPrefixes = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];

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

const monthNumber = (name: string) =>
  name.length < 3
    ? 0
    : months.findIndex((month) => month.toLowerCase().startsWith(name)) + 1;

function absoluteParts(text: string) {
  const iso = /^(\d{4})-(\d{1,2})-(\d{1,2})$/.exec(text);
  if (iso)
    return { year: Number(iso[1]), month: Number(iso[2]), day: Number(iso[3]) };

  const numeric = /^(\d{1,2})[/.](\d{1,2})(?:[/.](\d{4}))?$/.exec(text);
  if (numeric) {
    return {
      year: numeric[3],
      month: Number(numeric[1]),
      day: Number(numeric[2]),
    };
  }

  const monthFirst =
    /^(?:(?:sun|mon|tue|wed|thu|fri|sat)[a-z]* )?([a-z]+) (\d{1,2})(?: (\d{4}))?$/.exec(
      text,
    );
  if (monthFirst?.[1]) {
    return {
      year: monthFirst[3],
      month: monthNumber(monthFirst[1]),
      day: Number(monthFirst[2]),
    };
  }

  const dayFirst = /^(\d{1,2}) ([a-z]+)(?: (\d{4}))?$/.exec(text);
  if (dayFirst?.[2]) {
    return {
      year: dayFirst[3],
      month: monthNumber(dayFirst[2]),
      day: Number(dayFirst[1]),
    };
  }
}

function relativeDate(text: string, today: ISODate) {
  if (text.length >= 3 && "today".startsWith(text)) return today;
  if ((text.length >= 3 && "tomorrow".startsWith(text)) || text === "tmr")
    return addDays(today, 1);

  const weekdayMatch = /^(?:next )?(sun|mon|tue|wed|thu|fri|sat)[a-z]*$/.exec(
    text,
  );
  if (weekdayMatch?.[1])
    return nextWeekday(today, weekdayPrefixes.indexOf(weekdayMatch[1]));

  const relative = /^in (\d{1,3}) (days?|weeks?)$/.exec(text);
  if (relative?.[2])
    return addDays(
      today,
      Number(relative[1]) * (relative[2].startsWith("w") ? 7 : 1),
    );
}

export function parseDateText(
  input: string,
  today: ISODate,
  mode: "deadline" | "range" | "review",
): ParsedDate {
  const text = input
    .normalize("NFD")
    .replace(/\p{M}/gu, "")
    .toLowerCase()
    .replace(/[,\s]+/g, " ")
    .trim();
  if (!text) return { status: "empty" };

  if (mode === "deadline" || mode === "review") {
    const relative = relativeDate(text, today);
    if (relative) return { status: "valid", date: relative };
  }

  const parts = absoluteParts(text);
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
