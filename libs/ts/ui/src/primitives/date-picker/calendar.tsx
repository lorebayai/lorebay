import { useTranslations } from "#translator";
import {
  addDays,
  addMonths,
  endOfMonth,
  endOfWeek,
  startOfMonth,
  startOfWeek,
  weekday,
  type ISODate,
} from "@ui-sdk/core/date";
import {
  CalendarDay,
  CalendarGrid,
  CalendarNext,
  CalendarPrevious,
  CalendarWeekday,
  CalendarWeekdays,
  CalendarWeeks,
} from "@ui-sdk/react/date-picker";
import { ChevronLeft, ChevronRight, CircleAlert } from "lucide-react";
import { useId, type KeyboardEvent } from "react";
import { useFormats } from "../../format";
import { Icon } from "../../icon";
import { cx } from "../../styles/cx";
import { IconButton } from "../icon-button";
import styles from "./date-picker.module.css";

export function MonthNavigation() {
  const t = useTranslations();
  const previousLabel = t("ui.primitives.datePicker.previousMonth");
  const nextLabel = t("ui.primitives.datePicker.nextMonth");
  return (
    <>
      <CalendarPrevious
        aria-label={previousLabel}
        className={cx(styles.monthStep, styles.previous)}
        render={
          <IconButton icon={ChevronLeft} label={previousLabel} size="sm" />
        }
      >
        <Icon icon={ChevronLeft} />
      </CalendarPrevious>
      <CalendarNext
        aria-label={nextLabel}
        className={cx(styles.monthStep, styles.next)}
        render={<IconButton icon={ChevronRight} label={nextLabel} size="sm" />}
      >
        <Icon icon={ChevronRight} />
      </CalendarNext>
    </>
  );
}

interface MonthProps {
  month: string;
  offset?: number;
  preview?: ISODate | null;
  range?: { from: ISODate | null; to: ISODate | null };
}

export function Month({ month, offset = 0, preview, range }: MonthProps) {
  const title = useId();
  const { firstWeekday, dateTime, number } = useFormats();
  const date = addMonths(`${month}-01`, offset);
  return (
    <div className={styles.month}>
      <p id={title} className={styles.monthTitle} aria-live="polite">
        {dateTime(date, { month: "long", year: "numeric" })}
      </p>
      <CalendarGrid
        offset={offset}
        className={styles.monthGrid}
        aria-labelledby={title}
      >
        <CalendarWeekdays className={styles.weekdays}>
          {(index) => <CalendarWeekday index={index} />}
        </CalendarWeekdays>
        <CalendarWeeks className={styles.weeks}>
          {({ date }) => {
            const from = range?.from;
            const to = range?.to;
            const inBand = Boolean(
              to && from !== to && (!from || date >= from) && date <= to,
            );
            const endpoint = date === from || date === to;
            const leftEdge =
              weekday(date) === firstWeekday || date === startOfMonth(date);
            const rightEdge =
              weekday(date) === (firstWeekday + 6) % 7 ||
              date === endOfMonth(date);
            return (
              <CalendarDay
                value={date}
                className={styles.cell}
                data-preview-date={date === preview ? "" : undefined}
                data-band={inBand ? "" : undefined}
                data-band-start={inBand && date === from ? "" : undefined}
                data-band-end={inBand && date === to ? "" : undefined}
                data-left-edge={inBand && leftEdge ? "" : undefined}
                data-right-edge={inBand && rightEdge ? "" : undefined}
                data-endpoint={endpoint ? "" : undefined}
              >
                <span className={styles.day}>
                  {number(Number(date.slice(8)))}
                </span>
              </CalendarDay>
            );
          }}
        </CalendarWeeks>
      </CalendarGrid>
    </div>
  );
}

export function DateError({ id, children }: { id: string; children: string }) {
  return (
    <p id={id} className={styles.error} role="alert">
      <Icon icon={CircleAlert} className={styles.smallIcon} />
      <span>{children}</span>
    </p>
  );
}

export function focusedDay(target: EventTarget | null) {
  return target instanceof Element
    ? target.closest<HTMLElement>("[data-slot='calendar-day']")
    : null;
}

function navigationDate(
  event: KeyboardEvent,
  date: ISODate,
  firstWeekday: number,
) {
  const direction =
    getComputedStyle(event.currentTarget).direction === "rtl" ? -1 : 1;
  switch (event.key) {
    case "ArrowLeft":
      return addDays(date, -direction);
    case "ArrowRight":
      return addDays(date, direction);
    case "ArrowUp":
      return addDays(date, -7);
    case "ArrowDown":
      return addDays(date, 7);
    case "Home":
      return startOfWeek(date, firstWeekday);
    case "End":
      return endOfWeek(date, firstWeekday);
    case "PageUp":
      return addMonths(date, event.shiftKey ? -12 : -1);
    case "PageDown":
      return addMonths(date, event.shiftKey ? 12 : 1);
    default:
      return date;
  }
}

export function stopAtCalendarBoundary(
  event: KeyboardEvent,
  firstWeekday: number,
  bounds: { min?: ISODate; max?: ISODate },
) {
  const date = focusedDay(event.target)?.dataset.value;
  if (!date) return;
  const next = navigationDate(event, date, firstWeekday);
  // The grid clamps at its bounds, but an attempted key move out of view leaves focus where it was.
  if ((bounds.min && next < bounds.min) || (bounds.max && next > bounds.max)) {
    event.preventDefault();
    event.stopPropagation();
  }
}
