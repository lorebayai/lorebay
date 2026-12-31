"use client";

import { useTranslations } from "#translator";
import {
  addDays,
  addMonths,
  daysBetween,
  endOfMonth,
  todayDate,
  type ISODate,
} from "@ui-sdk/core/date";
import { Calendar } from "@ui-sdk/react/calendar";
import { Calendar as CalendarIcon, ChevronDown } from "lucide-react";
import { useId, useRef, useState, useSyncExternalStore } from "react";
import { useFormats } from "../../format";
import { Icon } from "../../icon";
import { cx } from "../../styles/cx";
import { Button } from "../button";
import { Input } from "../input";
import {
  Popover,
  PopoverContent,
  PopoverTitle,
  PopoverTrigger,
} from "../popover";
import { VisuallyHidden } from "../visually-hidden";
import {
  DateError,
  focusedDay,
  Month,
  MonthNavigation,
  stopAtCalendarBoundary,
} from "./calendar";
import {
  fullDate,
  parseDateText,
  rangeLabel,
  rangePresets,
  shortDate,
  type DateRangeValue,
} from "./dates";
import styles from "./date-picker.module.css";

export interface DateRangePickerProps {
  className?: string;
  disabled?: boolean;
  defaultOpen?: boolean;
  value?: DateRangeValue;
  /** Defaults to the last 30 days, including today. */
  defaultValue?: DateRangeValue;
  onValueChange?: (range: DateRangeValue) => void;
  /** Today's calendar day. Defaults to the browser's local day. */
  today?: ISODate;
  /** The ID of a visible label associated with the range trigger. */
  labelId?: string;
}

const narrow = "(width <= 740px)";
function subscribe(onChange: () => void) {
  const media = window.matchMedia(narrow);
  media.addEventListener("change", onChange);
  return () => {
    media.removeEventListener("change", onChange);
  };
}

const getNarrow = () => window.matchMedia(narrow).matches;
const serverNarrow = () => false;
const monthOf = (date: ISODate) => date.slice(0, 7);
const sortRange = (from: ISODate | null, to: ISODate): DateRangeValue =>
  from && from > to ? { from: to, to: from } : { from, to };
type RangeDraft =
  DateRangeValue | { from: ISODate | null; to: null; preset?: never };
type Endpoint = "from" | "to";
type FieldError = { field: Endpoint; code: "future" | "invalid" };

export function DateRangePicker({
  className,
  disabled,
  defaultOpen = false,
  value,
  defaultValue,
  onValueChange,
  today = todayDate(),
  labelId,
}: DateRangePickerProps) {
  const [uncontrolled, setUncontrolled] = useState<DateRangeValue>(
    () =>
      defaultValue ?? {
        from: addDays(today, -29),
        to: today,
        preset: "last-30-days",
      },
  );
  const applied = value ?? uncontrolled;
  const [open, setOpen] = useState(defaultOpen && !disabled);
  const [draft, setDraft] = useState<RangeDraft>(applied);
  const [hover, setHover] = useState<ISODate | null>(null);
  const [calendarKey, setCalendarKey] = useState(0);
  const [month, setMonth] = useState(monthOf(applied.to));
  const [text, setText] = useState<Partial<Record<Endpoint, string>>>({});
  const [error, setError] = useState<FieldError | null>(null);
  const [focusedField, setFocusedField] = useState<Endpoint | null>(null);
  const narrowLayout = useSyncExternalStore(subscribe, getNarrow, serverNarrow);
  const fromInput = useRef<HTMLInputElement>(null);
  const presetGroup = useRef<HTMLDivElement>(null);
  const errorId = useId();
  const valueId = useId();
  if (disabled && open) setOpen(false);

  const pending = draft.to === null;
  const t = useTranslations();
  const { locale, firstWeekday, number } = useFormats();
  // A phone's field can't hold a date spelled out in Chinese; typing reads the ISO one.
  const isoFields = narrowLayout && !locale.startsWith("en");
  const fieldDate = (day: ISODate) => (isoFields ? day : fullDate(locale, day));
  const presetOptions = rangePresets(t, today);
  const firstMonth = narrowLayout
    ? month
    : monthOf(addMonths(`${month}-01`, -1));
  const displayRange = pending && hover ? sortRange(draft.from, hover) : draft;
  const selected: [ISODate, ISODate] | null =
    draft.to && draft.from ? [draft.from, draft.to] : null;
  const dayCount =
    draft.to && draft.from ? daysBetween(draft.from, draft.to) + 1 : 0;
  const span = pending
    ? t("ui.primitives.dateRangePicker.pickLastDay")
    : draft.from
      ? t("ui.primitives.dateRangePicker.days", {
          count: dayCount,
          formatted: number(dayCount),
        })
      : t("ui.primitives.dateRangePicker.everything");
  const dirtyField =
    focusedField && text[focusedField] !== undefined ? focusedField : null;
  const liveResult = dirtyField
    ? parseDateText(text[dirtyField] ?? "", today, "range", locale)
    : null;
  const validLiveField =
    !liveResult ||
    liveResult.status === "valid" ||
    (liveResult.status === "empty" && dirtyField === "from");

  function replaceDraft(next: RangeDraft) {
    if (pending && next.to !== null) setCalendarKey((key) => key + 1);
    setDraft(next);
    setHover(null);
    setText({});
    setError(null);
    const date = next.to ?? next.from;
    if (date) setMonth(monthOf(date));
  }

  function changeOpen(next: boolean) {
    if (next) replaceDraft(applied);
    setOpen(next);
  }

  function readField(field: Endpoint, raw: string): RangeDraft | null {
    const result = parseDateText(raw, today, "range", locale);
    if (field === "to") {
      return result.status === "valid"
        ? sortRange(draft.from, result.date)
        : null;
    }
    if (result.status === "empty") return { from: null, to: draft.to };
    if (result.status !== "valid") return null;
    return pending
      ? { from: result.date, to: null }
      : sortRange(result.date, draft.to);
  }

  function commitField(field: Endpoint, raw: string) {
    const next = readField(field, raw);
    if (next) {
      replaceDraft(next);
    } else {
      const result = parseDateText(raw, today, "range", locale);
      setError({
        field,
        code: result.status === "future" ? "future" : "invalid",
      });
    }
    return next;
  }

  function apply() {
    if (disabled || pending) return;
    const next = dirtyField
      ? commitField(dirtyField, text[dirtyField] ?? "")
      : draft;
    if (!next || next.to === null) return;
    if (value === undefined) setUncontrolled(next);
    if (
      next.from !== applied.from ||
      next.to !== applied.to ||
      next.preset !== applied.preset
    )
      onValueChange?.(next);
    setOpen(false);
  }

  function field(endpoint: Endpoint) {
    const day = draft[endpoint];
    const issue = error?.field === endpoint ? error : null;
    return (
      <label className={styles.rangeField}>
        {endpoint === "from"
          ? t("ui.primitives.dateRangePicker.from")
          : t("ui.primitives.dateRangePicker.to")}
        <Input
          ref={endpoint === "from" ? fromInput : undefined}
          size="sm"
          className={styles.rangeInput}
          value={text[endpoint] ?? (day ? fieldDate(day) : "")}
          placeholder={
            endpoint === "from"
              ? t("ui.primitives.dateRangePicker.firstDay")
              : undefined
          }
          autoComplete="off"
          spellCheck={false}
          aria-invalid={issue ? true : undefined}
          aria-describedby={issue ? errorId : undefined}
          onFocus={() => {
            setFocusedField(endpoint);
          }}
          onChange={(event) => {
            const raw = event.currentTarget.value;
            setText((previous) => ({ ...previous, [endpoint]: raw }));
            if (issue && readField(endpoint, raw)) setError(null);
          }}
          onBlur={() => {
            setFocusedField(null);
            if (text[endpoint] !== undefined)
              commitField(endpoint, text[endpoint]);
          }}
          onKeyDown={(event) => {
            if (event.key !== "Enter" || event.nativeEvent.isComposing) return;
            event.preventDefault();
            if (text[endpoint] !== undefined)
              commitField(endpoint, text[endpoint]);
          }}
        />
      </label>
    );
  }

  return (
    <Popover open={open} onOpenChange={changeOpen} presentation="popover">
      <PopoverTrigger
        className={cx(styles.rangeTrigger, className)}
        disabled={disabled}
        aria-labelledby={labelId ? `${labelId} ${valueId}` : valueId}
      >
        <Icon icon={CalendarIcon} />
        <span id={valueId}>{rangeLabel(t, locale, applied, today)}</span>
        <Icon icon={ChevronDown} className={styles.smallIcon} />
      </PopoverTrigger>
      <PopoverContent
        className={cx(styles.popup, styles.range)}
        data-compact={narrowLayout ? "" : undefined}
        aria-label={t("ui.primitives.dateRangePicker.title")}
        sideOffset={6}
        initialFocus={() =>
          presetGroup.current?.querySelector<HTMLElement>(
            '[aria-pressed="true"]',
          ) ?? fromInput.current
        }
        finalFocus="trigger"
        onKeyDownCapture={(event) => {
          if (
            event.key === "Escape" &&
            pending &&
            !event.nativeEvent.isComposing
          ) {
            event.preventDefault();
            event.stopPropagation();
            setOpen(false);
          } else {
            stopAtCalendarBoundary(event, firstWeekday, {
              max: endOfMonth(today),
            });
          }
        }}
      >
        <PopoverTitle render={<VisuallyHidden />}>
          {t("ui.primitives.dateRangePicker.title")}
        </PopoverTitle>
        <div
          ref={presetGroup}
          className={styles.rangePresets}
          role="group"
          aria-label={t("ui.primitives.dateRangePicker.presets")}
        >
          {presetOptions.map(([preset, label, from]) => (
            <Button
              key={preset}
              variant="ghost"
              size="sm"
              className={styles.rangePreset}
              aria-pressed={draft.preset === preset}
              onClick={() => {
                replaceDraft({ from, to: today, preset });
              }}
            >
              {label}
            </Button>
          ))}
        </div>
        <div className={styles.rangeMain}>
          <div className={styles.rangeFields}>
            {field("from")}
            <span className={styles.rangeDash} aria-hidden="true">
              –
            </span>
            {field("to")}
          </div>
          {error && (
            <DateError id={errorId}>
              {error.code === "future"
                ? t("ui.primitives.dateRangePicker.futureError")
                : t("ui.primitives.dateRangePicker.invalidError", {
                    example: isoFields
                      ? addDays(today, -29)
                      : shortDate(locale, addDays(today, -29), today),
                  })}
            </DateError>
          )}
          <Calendar
            key={calendarKey}
            className={styles.rangeMonths}
            mode="range"
            value={selected}
            month={firstMonth}
            months={narrowLayout ? 1 : 2}
            pageBy="month"
            locale={locale}
            weekStartsOn={firstWeekday}
            weekdayFormat="narrow"
            fixedWeeks={false}
            showOutsideDays={false}
            today={today}
            max={endOfMonth(today)}
            unavailable={{ after: today }}
            onMonthChange={(next) => {
              setMonth(
                narrowLayout ? next : monthOf(addMonths(`${next}-01`, 1)),
              );
            }}
            onAnchorChange={(next) => {
              if (!next) return;
              setDraft({ from: next, to: null });
              setHover(null);
              setText({});
              setError(null);
            }}
            onFocusedChange={(date, details) => {
              if (pending && details.reason === "list-navigation")
                setHover(date <= today ? date : null);
            }}
            onValueChange={(_, details) => {
              // The typed start can differ from the calendar's original anchor.
              const end = focusedDay(details.event?.target ?? null)?.dataset
                .value;
              if (!pending || !end) return;
              setDraft(sortRange(draft.from, end));
              setHover(null);
              setText({});
              setError(null);
            }}
            onPointerMove={(event) => {
              if (!pending || event.pointerType !== "mouse") return;
              const day = focusedDay(event.target)?.dataset.value;
              setHover(day && day <= today ? day : null);
            }}
            onPointerLeave={(event) => {
              if (event.pointerType === "mouse") setHover(null);
            }}
          >
            <MonthNavigation />
            <Month month={firstMonth} range={displayRange} />
            {!narrowLayout && (
              <Month month={firstMonth} offset={1} range={displayRange} />
            )}
          </Calendar>
          <div className={styles.rangeFooter}>
            <span className={styles.rangeSpan} aria-live="polite">
              {!error && span}
            </span>
            <Button
              variant="ghost"
              onClick={() => {
                setOpen(false);
              }}
            >
              {t("ui.primitives.dateRangePicker.cancel")}
            </Button>
            <Button
              variant="primary"
              disabled={Boolean(
                disabled || pending || error || !validLiveField,
              )}
              onClick={apply}
            >
              {t("ui.primitives.dateRangePicker.apply")}
            </Button>
          </div>
        </div>
      </PopoverContent>
    </Popover>
  );
}
