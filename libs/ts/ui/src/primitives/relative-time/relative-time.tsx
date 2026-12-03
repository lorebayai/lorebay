"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { useCallback, useSyncExternalStore } from "react";
import { Tooltip, TooltipContent, TooltipTrigger } from "../tooltip";
import styles from "./relative-time.module.css";

const minute = 60_000;
const hour = 60 * minute;
const day = 24 * hour;

export type RelativeTimeProps = Omit<
  PartProps<"time">,
  "children" | "dateTime"
> & {
  /** An ISO timestamp, Date, or Unix time in milliseconds. */
  dateTime: string | Date | number;
  variant?: "compact" | "graded" | "sentence";
  size?: "default" | "phone";
  /** A controlled reference time in milliseconds, for views with their own clock. */
  now?: number;
  /** Calendar labels use the viewer's local time unless set to UTC. */
  timeZone?: "UTC";
  /** Words before the timestamp in the tooltip, such as “Last heard”. */
  tooltipPrefix?: string;
  defaultTooltipOpen?: boolean;
};

function civilDate(date: Date, currentYear?: number, timeZone?: "UTC") {
  const year = timeZone === "UTC" ? date.getUTCFullYear() : date.getFullYear();
  return date.toLocaleDateString("en-US", {
    month: "short",
    day: "numeric",
    year: year === currentYear ? undefined : "numeric",
    timeZone,
  });
}

function clockTime(date: Date, timeZone?: "UTC") {
  return date.toLocaleTimeString("en-US", {
    hour: "numeric",
    minute: "2-digit",
    timeZone,
  });
}

function ageLabel(age: number) {
  if (age < minute) return "now";
  if (age < hour) return `${Math.floor(age / minute).toString()} min`;
  if (age < day) return `${Math.floor(age / hour).toString()} h`;
  return `${Math.floor(age / day).toString()} d`;
}

function displayLabel(
  date: Date,
  reference: number | null,
  variant: NonNullable<RelativeTimeProps["variant"]>,
  dateLabel: string,
  timeZone?: "UTC",
) {
  if (reference === null) return dateLabel;
  const current = new Date(reference);
  const age = reference - date.getTime();

  if (variant === "graded") {
    const dateOptions = { timeZone };
    if (
      date.toLocaleDateString("en-US", dateOptions) ===
      current.toLocaleDateString("en-US", dateOptions)
    ) {
      return clockTime(date, timeZone);
    }
    const startOfWeek = new Date(current);
    if (timeZone === "UTC") {
      startOfWeek.setUTCDate(current.getUTCDate() - current.getUTCDay());
      startOfWeek.setUTCHours(0, 0, 0, 0);
    } else {
      startOfWeek.setDate(current.getDate() - current.getDay());
      startOfWeek.setHours(0, 0, 0, 0);
    }
    if (age >= 0 && date >= startOfWeek) {
      return date.toLocaleDateString("en-US", { weekday: "long", timeZone });
    }
    return dateLabel;
  }

  if (age < 0 || age >= 7 * day) return dateLabel;
  const label = ageLabel(age);
  return variant === "sentence" && age >= minute ? `${label} ago` : label;
}

export function RelativeTime({
  dateTime,
  now,
  timeZone: displayZone,
  variant = "compact",
  size = "default",
  tooltipPrefix,
  defaultTooltipOpen,
  className,
  render,
  "aria-describedby": descriptionId,
  ...props
}: RelativeTimeProps) {
  const timestamp = new Date(dateTime).getTime();
  const origin = variant === "graded" ? 0 : timestamp;
  const live = now === undefined && Number.isFinite(timestamp);
  const getTime = useCallback(
    () => now ?? origin + Math.floor((Date.now() - origin) / minute) * minute,
    [now, origin],
  );
  const subscribe = useCallback(
    (update: () => void) => {
      if (!live) return () => {};
      let timer: ReturnType<typeof setTimeout>;
      const schedule = () => {
        timer = setTimeout(
          () => {
            update();
            schedule();
          },
          Math.max(1, getTime() + minute - Date.now()),
        );
      };
      schedule();
      return () => {
        clearTimeout(timer);
      };
    },
    [getTime, live],
  );
  const reference = useSyncExternalStore(subscribe, getTime, () => now ?? null);

  if (!Number.isFinite(timestamp)) return null;

  const date = new Date(timestamp);
  const timeZone = reference === null ? "UTC" : displayZone;
  const current = reference === null ? undefined : new Date(reference);
  const currentYear =
    timeZone === "UTC" ? current?.getUTCFullYear() : current?.getFullYear();
  const dateLabel = civilDate(date, currentYear, timeZone);
  const weekday = date.toLocaleDateString("en-US", {
    weekday: "short",
    timeZone,
  });
  const exact = `${weekday}, ${dateLabel} at ${clockTime(date, timeZone)}`;

  return (
    <Tooltip type="description" toggleable defaultOpen={defaultTooltipOpen}>
      <TooltipTrigger
        className={styles.time}
        render={(triggerProps) =>
          renderElement(
            "time",
            mergeProps(
              { ...triggerProps, type: undefined, role: undefined },
              {
                dateTime: date.toISOString(),
                "data-variant": variant,
                "data-size": size,
                tabIndex: 0,
                className,
                "aria-describedby":
                  [descriptionId, triggerProps["aria-describedby"]]
                    .filter(Boolean)
                    .join(" ") || undefined,
                children: displayLabel(
                  date,
                  reference,
                  variant,
                  dateLabel,
                  timeZone,
                ),
              },
              props,
            ),
            render,
          )
        }
      />
      <TooltipContent align="center" sideOffset={6}>
        {tooltipPrefix ? `${tooltipPrefix} ${exact}` : exact}
      </TooltipContent>
    </Tooltip>
  );
}
