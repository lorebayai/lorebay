"use client";

import { useState } from "react";
import type { FocusEvent, KeyboardEvent } from "react";
import { useFormats } from "../../format";
import { Input, type InputProps } from "../input";
import { cx } from "../../styles/cx";
import styles from "./time-input.module.css";

type Clock = "12" | "24";

export type TimeInputProps = Omit<
  InputProps,
  | "value"
  | "defaultValue"
  | "onValueChange"
  | "controller"
  | "render"
  | "size"
  | "type"
  | "inputMode"
> & {
  appearance?: "settings";
  clock?: Clock;
  /** Whole minutes since midnight, from 0 to 1439, or null when empty. */
  value?: number | null;
  /** Initial minutes since midnight for an uncontrolled input. */
  defaultValue?: number | null;
  /** Reports a changed value after commit or keyboard stepping. */
  onValueChange?: (value: number | null) => void;
  /** Reports when a commit fails or a failed edit is resolved. */
  onInvalidChange?: (invalid: boolean) => void;
};

const minutesPerDay = 24 * 60;
const minutesPerPeriod = minutesPerDay / 2;
const step = 15;

function formatTime(
  value: number | null,
  clock: Clock,
  clockTime: (hhmm: string) => string,
) {
  if (value === null) return "";

  const hhmm = `${String(Math.floor(value / 60)).padStart(2, "0")}:${String(value % 60).padStart(2, "0")}`;
  return clock === "24" ? hhmm : clockTime(hhmm);
}

function normalizeTimeText(raw: string) {
  return raw.normalize("NFKC").toLowerCase().replace(/[\s.]/gu, "");
}

function stripDayPeriod(
  text: string,
  dayPeriods: { am: string; pm: string },
): { rest: string; period?: "am" | "pm" } {
  const candidates: readonly (readonly [string, "am" | "pm"])[] = [
    [normalizeTimeText(dayPeriods.am), "am"],
    [normalizeTimeText(dayPeriods.pm), "pm"],
  ];
  for (const [token, period] of candidates) {
    if (!token) continue;
    if (text.startsWith(token)) {
      return { rest: text.slice(token.length), period };
    }
    if (text.endsWith(token)) {
      return { rest: text.slice(0, -token.length), period };
    }
  }
  return { rest: text };
}

function parseTime(
  raw: string,
  dayPeriods: { am: string; pm: string },
): number | null | undefined {
  const text = normalizeTimeText(raw);
  if (!text) return null;
  if (text === "noon") return minutesPerPeriod;
  if (text === "midnight") return 0;

  const { rest, period: localePeriod } = stripDayPeriod(text, dayPeriods);
  const match = /^(\d{1,2})(?::?(\d{2}))?(a|am|p|pm)?$/u.exec(rest);
  if (!match) return undefined;

  const suffixPeriod = match[3]
    ? match[3][0] === "p"
      ? "pm"
      : "am"
    : undefined;
  if (localePeriod && suffixPeriod) return undefined;

  const hour = Number(match[1]);
  const minute = Number(match[2] ?? 0);
  const period = localePeriod ?? suffixPeriod;
  if (minute > 59 || (period ? hour < 1 || hour > 12 : hour > 23)) {
    return undefined;
  }
  const hours = period ? (hour % 12) + (period === "pm" ? 12 : 0) : hour;
  return hours * 60 + minute;
}

function stepTime(value: number | null, up: boolean) {
  if (value === null) return 8 * 60;

  const steps = value / step;
  const next = up ? Math.floor(steps) + 1 : Math.ceil(steps) - 1;
  return (next * step + minutesPerDay) % minutesPerDay;
}

export function TimeInput({
  appearance,
  clock: clockProp,
  value,
  defaultValue = null,
  onValueChange,
  onInvalidChange,
  onBlur,
  onKeyDown,
  onChange,
  className,
  "aria-invalid": ariaInvalid,
  ...props
}: TimeInputProps) {
  const { clockTime, hourCycle, dayPeriods } = useFormats();
  const clock = clockProp ?? hourCycle;
  const [localValue, setLocalValue] = useState(defaultValue);
  const [draft, setDraft] = useState<string | null>(null);
  const [invalid, setInvalid] = useState(false);
  const committed = value === undefined ? localValue : value;
  const canonical = formatTime(committed, clock, clockTime);

  function updateInvalid(next: boolean) {
    if (next === invalid) return;
    setInvalid(next);
    onInvalidChange?.(next);
  }

  function accept(next: number | null) {
    setDraft(null);
    updateInvalid(false);
    if (next === committed) return;
    if (value === undefined) setLocalValue(next);
    onValueChange?.(next);
  }

  function commit(text: string) {
    const parsed = parseTime(text, dayPeriods);
    if (parsed === undefined) {
      updateInvalid(true);
      return;
    }
    accept(parsed);
  }

  function handleBlur(event: FocusEvent<HTMLInputElement>) {
    onBlur?.(event);
    if (
      !event.defaultPrevented &&
      !event.currentTarget.readOnly &&
      draft !== null
    ) {
      commit(event.currentTarget.value);
    }
  }

  function handleKeyDown(event: KeyboardEvent<HTMLInputElement>) {
    onKeyDown?.(event);
    if (
      event.defaultPrevented ||
      event.currentTarget.readOnly ||
      event.nativeEvent.isComposing ||
      event.altKey ||
      event.ctrlKey ||
      event.metaKey
    ) {
      return;
    }

    const input = event.currentTarget;
    if (event.key === "Enter") {
      event.preventDefault();
      if (draft === null) accept(committed);
      else commit(input.value);
      return;
    }
    if (event.key === "Escape" && (invalid || input.value !== canonical)) {
      event.preventDefault();
      setDraft(null);
      updateInvalid(false);
      return;
    }

    const typed =
      draft === null ? committed : parseTime(input.value, dayPeriods);
    if (event.key === "ArrowUp" || event.key === "ArrowDown") {
      event.preventDefault();
      accept(stepTime(typed ?? committed, event.key === "ArrowUp"));
      input.setSelectionRange(input.value.length, input.value.length);
      return;
    }

    const key = event.key.toLowerCase();
    if (
      clock === "12" &&
      draft === null &&
      typed != null &&
      (key === "a" || key === "p")
    ) {
      event.preventDefault();
      const offset = key === "p" ? minutesPerPeriod : 0;
      accept((typed % minutesPerPeriod) + offset);
      input.setSelectionRange(input.value.length, input.value.length);
    }
  }

  return (
    <Input
      autoComplete="off"
      spellCheck={false}
      enterKeyHint="done"
      {...props}
      type="text"
      inputMode="text"
      className={cx(styles.time, className)}
      data-appearance={appearance}
      value={draft ?? canonical}
      aria-invalid={invalid || ariaInvalid}
      onValueChange={setDraft}
      onChange={onChange}
      onBlur={handleBlur}
      onKeyDown={handleKeyDown}
    />
  );
}
