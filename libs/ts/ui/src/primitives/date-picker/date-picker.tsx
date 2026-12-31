"use client";

import { useTranslations } from "#translator";
import {
  addDays,
  startOfMonth,
  todayDate,
  type ISODate,
} from "@ui-sdk/core/date";
import {
  DatePicker as UiDatePicker,
  DatePickerContent,
  DatePickerPreset,
  DatePickerTrigger,
  createDatePickerController,
} from "@ui-sdk/react/date-picker";
import { Calendar as CalendarIcon, CalendarX, X } from "lucide-react";
import {
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
  type ComponentProps,
  type ReactNode,
} from "react";
import { useFormats } from "../../format";
import { cx } from "../../styles/cx";
import { Button } from "../button";
import { IconButton } from "../icon-button";
import { Input } from "../input";
import {
  DateError,
  focusedDay,
  Month,
  MonthNavigation,
  stopAtCalendarBoundary,
} from "./calendar";
import {
  deadlineLabel,
  deadlinePresets,
  deadlineWord,
  parseDateText,
} from "./dates";
import styles from "./date-picker.module.css";

export type DatePickerProps = Pick<
  ComponentProps<typeof UiDatePicker>,
  "className" | "disabled" | "defaultOpen" | "presentation"
> & {
  /** A Gregorian ISO day in the caller's calendar, or null to clear the deadline. */
  value?: ISODate | null;
  defaultValue?: ISODate | null;
  onValueChange?: (date: ISODate | null) => void;
  /** Today's calendar day. Defaults to the browser's local day. */
  today?: ISODate;
  mode?: "deadline" | "review";
  allowClear?: boolean;
  footerExtra?: (close: () => void) => ReactNode;
  renderTrigger?: ComponentProps<typeof DatePickerTrigger>["render"];
  triggerChildren?: (value: ISODate | null, today: ISODate) => ReactNode;
  triggerLabel?: (value: ISODate | null, today: ISODate) => string;
  labels?: {
    title?: string;
    empty?: string;
    clear?: string;
    input?: string;
  };
};

type OpenChangeDetails = Parameters<
  NonNullable<ComponentProps<typeof UiDatePicker>["onOpenChange"]>
>[1];

const monthOf = (date: ISODate) => date.slice(0, 7);
const exampleDate = "2026-12-12";

export function DatePicker({
  className,
  disabled,
  defaultOpen = false,
  presentation = "auto",
  value,
  defaultValue = null,
  onValueChange,
  today = todayDate(),
  mode = "deadline",
  allowClear = true,
  footerExtra,
  renderTrigger,
  triggerChildren,
  triggerLabel,
  labels,
}: DatePickerProps) {
  const titleText = labels?.title ?? undefined;
  const emptyText = labels?.empty ?? undefined;
  const clearText = labels?.clear ?? undefined;
  const inputText = labels?.input ?? undefined;
  const [uncontrolled, setUncontrolled] = useState(defaultValue);
  const applied = value === undefined ? uncontrolled : value;
  const [open, setOpen] = useState(defaultOpen && !disabled);
  const [draft, setDraft] = useState(applied);
  const [previousApplied, setPreviousApplied] = useState(applied);
  const [sheetMounted, setSheetMounted] = useState(false);
  const allowPast = mode === "review";
  const [month, setMonth] = useState(
    monthOf(applied && (allowPast || applied >= today) ? applied : today),
  );
  const [text, setText] = useState<string | null>(null);
  const [error, setError] = useState<"" | "past" | "invalid">("");
  const [motion, setMotion] = useState<"instant" | "fade">();
  const [controller] = useState(createDatePickerController);
  const t = useTranslations();
  const { locale, firstWeekday, dateTime, monthDay } = useFormats();
  const example = locale.startsWith("en")
    ? monthDay(exampleDate)
    : addDays(today, 14);
  const errorMessage =
    error === "past"
      ? t("ui.primitives.datePicker.pastDate", { example })
      : error === "invalid"
        ? t("ui.primitives.datePicker.invalidDate", { example })
        : "";
  const errorId = useId();
  const content = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const done = useRef<HTMLButtonElement>(null);
  const focusText = useRef(false);
  const sheet = presentation === "sheet" || sheetMounted;
  const selection = sheet ? draft : applied;
  const trackSheet = useCallback((element: HTMLDivElement | null) => {
    setSheetMounted(element !== null);
  }, []);
  const parsed =
    text === null ? null : parseDateText(text, today, mode, locale);
  const preview =
    parsed?.status === "valid" && parsed.date !== selection
      ? parsed.date
      : null;
  const presets = deadlinePresets(t, today);

  if (disabled && open) setOpen(false);
  if (applied !== previousApplied) {
    setPreviousApplied(applied);
    if (open && !sheet && parsed?.status !== "valid") {
      setMonth(
        monthOf(applied && (allowPast || applied >= today) ? applied : today),
      );
    }
  }

  useEffect(() => {
    if (!open || !focusText.current) return;
    const frame = requestAnimationFrame(() => {
      input.current?.focus({ preventScroll: true });
      input.current?.select();
    });
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [open]);

  function changeOpen(next: boolean, details: OpenChangeDetails) {
    if (next) {
      setDraft(applied);
      setMonth(
        monthOf(applied && (allowPast || applied >= today) ? applied : today),
      );
      setText(null);
      setError("");
    }
    if (details.source === "keyboard" || details.source === "virtual") {
      setMotion("instant");
    } else if (
      details.reason !== "swipe" &&
      (window.matchMedia("(prefers-reduced-motion: reduce)").matches ||
        document.documentElement.dataset.motion === "reduce")
    ) {
      setMotion("fade");
    } else {
      setMotion(undefined);
    }
    focusText.current = next;
    setOpen(next);
  }

  function apply(date: ISODate | null, event?: Event) {
    if (disabled || (date === null && !allowClear)) return;
    if (value === undefined) setUncontrolled(date);
    if (date !== applied) onValueChange?.(date);
    controller.close({ event });
  }

  function choose(date: ISODate | null, event?: Event) {
    if (disabled || (date === null && !allowClear)) return;
    setText(null);
    setError("");
    if (content.current?.dataset.presentation === "sheet") {
      setDraft(date);
      setMonth(monthOf(date ?? today));
      if (date === null) done.current?.focus({ preventScroll: true });
    } else {
      apply(date, event);
    }
  }

  const extra = footerExtra?.(() => {
    controller.close();
  });
  const word = applied
    ? deadlineWord(t, locale, applied, today, allowPast && applied < today)
    : "";
  const label =
    triggerLabel?.(applied, today) ?? deadlineLabel(t, locale, applied, today);
  const dateName = applied
    ? dateTime(applied, {
        weekday: "long",
        month: "long",
        day: "numeric",
        year: "numeric",
      })
    : null;

  return (
    <UiDatePicker
      className={className}
      value={selection}
      today={today}
      min={allowPast ? undefined : startOfMonth(today)}
      unavailable={allowPast ? undefined : { before: today }}
      month={month}
      onMonthChange={setMonth}
      onValueChange={(next, details) => {
        if (typeof next === "string" || next === null)
          choose(next, details.event);
      }}
      open={open}
      onOpenChange={changeOpen}
      onOpenChangeComplete={() => {
        setMotion(undefined);
      }}
      controller={controller}
      disabled={disabled}
      presentation={presentation}
      closeOnSelect={false}
      locale={locale}
      weekStartsOn={firstWeekday}
      weekdayFormat="narrow"
      fixedWeeks={false}
      showOutsideDays={false}
    >
      <DatePickerTrigger
        className={renderTrigger ? undefined : styles.trigger}
        aria-label={label}
        aria-description={dateName ?? undefined}
        data-empty={applied === null ? "" : undefined}
        render={renderTrigger ?? <Button leadingIcon={CalendarIcon} />}
      >
        {triggerChildren ? triggerChildren(applied, today) : label}
      </DatePickerTrigger>
      <DatePickerContent
        className={cx(styles.popup, styles.deadline)}
        aria-label={titleText ?? t("ui.primitives.datePicker.deadline")}
        data-previewing={preview ? "" : undefined}
        data-date-motion={motion}
        data-instant={motion === "instant" ? "" : undefined}
        align="start"
        sideOffset={6}
        finalFocus="trigger"
        ref={content}
        render={(props, state) => (
          <div
            {...props}
            onClickCapture={(event) => {
              const selected = focusedDay(event.target);
              if (
                state.presentation === "popover" &&
                selected?.dataset.value === applied &&
                !selected.hasAttribute("aria-disabled")
              )
                apply(applied, event.nativeEvent);
            }}
            onKeyDownCapture={(event) => {
              if (!allowPast) {
                stopAtCalendarBoundary(event, firstWeekday, {
                  min: startOfMonth(today),
                });
              }
              if (
                state.presentation === "popover" &&
                !event.nativeEvent.isComposing &&
                (event.key === "Enter" || event.key === " ")
              ) {
                const selected = focusedDay(event.target);
                if (
                  selected?.dataset.value === applied &&
                  !selected.hasAttribute("aria-disabled")
                ) {
                  event.preventDefault();
                  apply(applied, event.nativeEvent);
                }
              }
            }}
          >
            <div
              ref={state.presentation === "sheet" ? trackSheet : undefined}
              className={
                state.presentation === "sheet"
                  ? styles.sheetBody
                  : styles.deadlineBody
              }
            >
              {state.presentation === "sheet" ? (
                <div className={styles.sheetHeader}>
                  <strong
                    className={styles.word}
                    data-empty={draft === null ? "" : undefined}
                    aria-live="polite"
                  >
                    {draft
                      ? deadlineWord(
                          t,
                          locale,
                          draft,
                          today,
                          allowPast && draft < today,
                        )
                      : (emptyText ?? t("ui.primitives.datePicker.noDeadline"))}
                  </strong>
                  {allowClear && draft !== null && (
                    <IconButton
                      icon={X}
                      label={
                        clearText ?? t("ui.primitives.datePicker.clearDeadline")
                      }
                      className={styles.clearSheet}
                      onClick={() => {
                        choose(null);
                      }}
                    />
                  )}
                </div>
              ) : (
                <>
                  <Input
                    className={styles.wordInput}
                    ref={input}
                    value={text ?? word}
                    aria-label={
                      inputText ?? t("ui.primitives.datePicker.inputLabel")
                    }
                    aria-invalid={error ? true : undefined}
                    aria-describedby={error ? errorId : undefined}
                    placeholder={t(
                      "ui.primitives.datePicker.inputPlaceholder",
                      {
                        example,
                      },
                    )}
                    autoComplete="off"
                    spellCheck={false}
                    enterKeyHint="done"
                    onChange={(event) => {
                      const raw = event.currentTarget.value;
                      const result = parseDateText(raw, today, mode, locale);
                      setText(raw);
                      if (result.status === "valid")
                        setMonth(monthOf(result.date));
                      if (
                        result.status === "valid" ||
                        result.status === "empty"
                      )
                        setError("");
                    }}
                    onKeyDown={(event) => {
                      if (event.key === "ArrowDown") {
                        event.preventDefault();
                        const selected =
                          applied &&
                          (allowPast || applied >= today) &&
                          monthOf(applied) === month
                            ? applied
                            : null;
                        controller.focus(
                          preview ??
                            selected ??
                            (monthOf(today) === month ? today : `${month}-01`),
                        );
                        return;
                      }
                      if (
                        event.key !== "Enter" ||
                        event.nativeEvent.isComposing
                      )
                        return;
                      event.preventDefault();
                      if (text === null) {
                        choose(applied, event.nativeEvent);
                        return;
                      }
                      const result = parseDateText(
                        event.currentTarget.value,
                        today,
                        mode,
                        locale,
                      );
                      if (result.status === "empty" && !allowClear) {
                        setText(null);
                        return;
                      }
                      if (
                        result.status === "valid" ||
                        result.status === "empty"
                      ) {
                        choose(
                          result.status === "valid" ? result.date : null,
                          event.nativeEvent,
                        );
                      } else {
                        setError(result.status === "past" ? "past" : "invalid");
                        event.currentTarget.select();
                      }
                    }}
                  />
                  {errorMessage && (
                    <DateError id={errorId}>{errorMessage}</DateError>
                  )}
                </>
              )}
              <div
                className={styles.quickPicks}
                role="group"
                aria-label={t("ui.primitives.datePicker.quickPicks")}
              >
                {presets.map(([key, label, date]) => (
                  <DatePickerPreset
                    key={key}
                    value={date}
                    className={styles.quickPick}
                    onClick={(event) => {
                      if (date === applied && state.presentation === "popover")
                        apply(date, event.nativeEvent);
                    }}
                    render={<Button size="sm" />}
                  >
                    {label}
                  </DatePickerPreset>
                ))}
              </div>
              <div className={styles.deadlineMonth}>
                <MonthNavigation />
                <Month month={month} preview={preview} />
              </div>
              {state.presentation === "sheet" && extra && (
                <div className={styles.sheetExtra}>{extra}</div>
              )}
              {state.presentation === "sheet" ? (
                <Button
                  ref={done}
                  disabled={!allowClear && draft === null}
                  className={styles.done}
                  variant="primary"
                  size="touch"
                  onClick={(event) => {
                    apply(draft, event.nativeEvent);
                  }}
                >
                  {t("ui.primitives.datePicker.done")}
                </Button>
              ) : (
                (allowClear || extra) && (
                  <div className={styles.deadlineFooter}>
                    {allowClear && (
                      <Button
                        variant="ghost"
                        size="sm"
                        leadingIcon={CalendarX}
                        onClick={(event) => {
                          choose(null, event.nativeEvent);
                        }}
                      >
                        {emptyText ?? t("ui.primitives.datePicker.noDeadline")}
                      </Button>
                    )}
                    {extra}
                  </div>
                )
              )}
            </div>
          </div>
        )}
      />
    </UiDatePicker>
  );
}
