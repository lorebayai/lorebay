"use client";

import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import {
  createTimelineController,
  Timeline as UiTimeline,
  TimelineConnector,
  TimelineDescription,
  TimelineItem,
  TimelineMarker,
  TimelineTime,
  TimelineTitle,
} from "@ui-sdk/react/timeline";
import {
  useEffect,
  useRef,
  useState,
  type ComponentProps,
  type ReactNode,
} from "react";
import { useFormats } from "../../format";
import { Icon } from "../../icon";
import type { LucideIcon } from "lucide-react";
import { cx } from "../../styles/cx";
import { partClassName } from "../../styles/part-class-name";
import { Button } from "../button";
import { Delayed } from "../delayed";
import { Skeleton } from "../skeleton";
import styles from "./timeline.module.css";

type TimelineDate = { label: string; dateTime: string };

type TimelineEntry = {
  id: string;
  icon: LucideIcon;
} & (
  | {
      variant?: "event";
      title: ReactNode;
      date: TimelineDate;
      currentLabel?: ReactNode;
      metadata?: ReactNode;
      /** Hidden in narrow rails when actions provides an equivalent control. */
      inlineAction?: ReactNode;
      /** Row actions that stay visible in narrow rails and cover inlineAction. */
      actions?: ReactNode;
    }
  | { variant: "deleted"; content: ReactNode }
);

export type TimelineProps = Omit<
  ComponentProps<typeof UiTimeline>,
  "children" | "className" | "controller" | "feed" | "orientation" | "busy"
> & {
  className?: string;
  entries: readonly TimelineEntry[];
  loading?: boolean;
  singleMessage?: ReactNode;
  emptyMessage?: ReactNode;
  before?: ReactNode;
};

export function Timeline({
  entries,
  loading = false,
  singleMessage,
  emptyMessage,
  before,
  className,
  ...props
}: TimelineProps) {
  const t = useTranslations();
  const formats = useFormats();
  const [showOlder, setShowOlder] = useState(false);
  const [controller] = useState(createTimelineController);
  const focusAfterReveal = useRef<string | undefined>(undefined);
  const recentCount = 10;
  const visibleEntries = showOlder ? entries : entries.slice(0, recentCount);
  const olderCount = entries.length - visibleEntries.length;

  useEffect(() => {
    if (focusAfterReveal.current !== undefined) {
      controller.focus(focusAfterReveal.current);
      focusAfterReveal.current = undefined;
    }
  }, [controller, showOlder]);

  return (
    <div className={styles.rail}>
      {before}
      <UiTimeline
        {...props}
        className={cx(styles.list, className)}
        data-variant="rail"
        aria-busy={loading || props["aria-busy"]}
        controller={controller}
      >
        {!loading &&
          visibleEntries.map((entry) => {
            const deleted = entry.variant === "deleted";
            return (
              <TimelineItem
                key={entry.id}
                value={entry.id}
                status={
                  !deleted && entry.currentLabel != null ? "current" : undefined
                }
                className={styles.entry}
                data-variant={deleted ? "deleted" : "event"}
              >
                <TimelineMarker className={styles.marker}>
                  <Icon icon={entry.icon} className={styles.markerIcon} />
                </TimelineMarker>
                <TimelineConnector className={styles.connector} />
                {deleted ? (
                  <TimelineTitle className={styles.deletedContent}>
                    {entry.content}
                  </TimelineTitle>
                ) : (
                  <div className={styles.entryBody}>
                    <div className={styles.header}>
                      <TimelineTitle className={styles.title}>
                        {entry.title}
                        {entry.currentLabel != null && (
                          <>
                            {" "}
                            ·{" "}
                            <span className={styles.current}>
                              {entry.currentLabel}
                            </span>
                          </>
                        )}
                        {" · "}
                        <TimelineTime
                          className={styles.date}
                          dateTime={entry.date.dateTime}
                        >
                          {entry.date.label}
                        </TimelineTime>
                      </TimelineTitle>
                      {(entry.inlineAction != null ||
                        entry.actions != null) && (
                        <div className={styles.actions}>
                          {entry.inlineAction != null && (
                            <div className={styles.inlineAction}>
                              {entry.inlineAction}
                            </div>
                          )}
                          {entry.actions != null && (
                            <div className={styles.fallback}>
                              {entry.actions}
                            </div>
                          )}
                        </div>
                      )}
                    </div>
                    {entry.metadata != null && (
                      <TimelineDescription
                        className={styles.metadata}
                        render={<div />}
                      >
                        {entry.metadata}
                      </TimelineDescription>
                    )}
                  </div>
                )}
              </TimelineItem>
            );
          })}
      </UiTimeline>
      {loading && (
        <Delayed aria-hidden="true">
          {[1, 2, 3].map((row) => (
            <div key={row} className={styles.skeletonRow}>
              <Skeleton className={styles.skeletonTitle} />
              <Skeleton className={styles.skeletonMetadata} />
            </div>
          ))}
        </Delayed>
      )}
      {!loading && olderCount > 0 && (
        <Button
          className={styles.older}
          onClick={() => {
            focusAfterReveal.current = entries[recentCount]?.id;
            setShowOlder(true);
          }}
        >
          {t("ui.primitives.timeline.showOlder", {
            count: formats.number(olderCount),
          })}
        </Button>
      )}
      {!loading && entries.length === 1 && singleMessage != null && (
        <p className={styles.message}>{singleMessage}</p>
      )}
      {!loading && entries.length === 0 && emptyMessage != null && (
        <p className={styles.message}>{emptyMessage}</p>
      )}
    </div>
  );
}

type TimelineRow = {
  id: string;
} & (
  | {
      variant?: "event";
      title: ReactNode;
      date: TimelineDate;
      metadata: ReactNode;
      detail?: ReactNode;
      actions?: ReactNode;
    }
  | { variant: "deleted"; content: ReactNode }
);

export type TimelineRowsProps = Omit<PartProps<"div">, "children"> & {
  groups: readonly { label: string; rows: readonly TimelineRow[] }[];
};

export function TimelineRows({
  groups,
  className,
  render,
  ...props
}: TimelineRowsProps) {
  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.rows, className),
        "data-variant": "rows",
        children: (
          <>
            {groups.map(({ label, rows }) => (
              <div className={styles.rowGroup} key={label}>
                <p className={styles.groupLabel}>{label}</p>
                <ul className={styles.group} role="list" aria-label={label}>
                  {rows.map((row) => (
                    <li
                      key={row.id}
                      className={styles.row}
                      data-variant={row.variant ?? "event"}
                    >
                      {row.variant === "deleted" ? (
                        row.content
                      ) : (
                        <>
                          <span className={styles.rowTitle}>{row.title}</span>
                          <time
                            className={styles.date}
                            dateTime={row.date.dateTime}
                          >
                            {row.date.label}
                          </time>
                          <span className={styles.rowMetadata}>
                            {row.metadata}
                          </span>
                          <span className={styles.rowDetail}>{row.detail}</span>
                          {row.actions != null && (
                            <div className={styles.rowAction}>
                              {row.actions}
                            </div>
                          )}
                        </>
                      )}
                    </li>
                  ))}
                </ul>
              </div>
            ))}
          </>
        ),
      },
      props,
    ),
    render,
  );
}
