"use client";

import { useTranslations } from "#translator";
import { useState } from "react";
import type { FocusEvent, KeyboardEvent } from "react";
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
  periods: { am: string; pm: string },
) {
  if (value === null) return "";

  const hours = Math.floor(value / 60);
  const minutes = String(value % 60).padStart(2, "0");
  if (clock === "24") return `${String(hours).padStart(2, "0")}:${minutes}`;
  return `${String(hours % 12 || 12)}:${minutes} ${hours < 12 ? periods.am : periods.pm}`;
}

function parseTime(raw: string): number | null | undefined {
  const text = raw.toLowerCase().replace(/[\s.]/g, "");
  if (!text) return null;
  if (text === "noon") return minutesPerPeriod;
  if (text === "midnight") return 0;

  const match = /^(\d{1,2})(?::?(\d{2}))?(a|am|p|pm)?$/.exec(text);
  if (!match) return undefined;

  const hour = Number(match[1]);
  const minute = Number(match[2] ?? 0);
  const period = match[3];
  if (minute > 59 || (period ? hour < 1 || hour > 12 : hour > 23)) {
    return undefined;
  }
  const hours = period ? (hour % 12) + (period[0] === "p" ? 12 : 0) : hour;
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
  clock = "12",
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
  const t = useTranslations();
  const [localValue, setLocalValue] = useState(defaultValue);
  const [draft, setDraft] = useState<string | null>(null);
  const [invalid, setInvalid] = useState(false);
  const committed = value === undefined ? localValue : value;
  const canonical = formatTime(committed, clock, {
    am: t("ui.primitives.timeInput.am"),
    pm: t("ui.primitives.timeInput.pm"),
  });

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
    const parsed = parseTime(text);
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
      commit(input.value);
      return;
    }
    if (event.key === "Escape" && (invalid || input.value !== canonical)) {
      event.preventDefault();
      setDraft(null);
      updateInvalid(false);
      return;
    }

    const typed = draft === null ? committed : parseTime(input.value);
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
