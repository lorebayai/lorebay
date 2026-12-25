"use client";

import { useTranslations } from "#translator";
import {
  Pagination as UiPagination,
  PaginationEllipsis as UiPaginationEllipsis,
  PaginationItem as UiPaginationItem,
  PaginationLink as UiPaginationLink,
  PaginationList as UiPaginationList,
  PaginationNext as UiPaginationNext,
  PaginationPrevious as UiPaginationPrevious,
  type PaginationRangeItem,
} from "@ui-sdk/react/pagination";
import { ChevronLeft, ChevronRight } from "lucide-react";
import type { ComponentProps, ReactNode } from "react";
import { useFormats } from "../../format";
import { Icon } from "../../icon";
import { cx } from "../../styles/cx";
import styles from "./pagination.module.css";

function normalizeWindowCount(count: number) {
  return Number.isFinite(count) ? Math.max(0, Math.floor(count)) : 1;
}

export interface PaginationLabels {
  /** The visible Previous step; compact pagination shows only its chevron. */
  previous: string;
  /** The accessible name of the Previous step. */
  previousPage: string;
  next: string;
  nextPage: string;
  /** The accessible name of a numbered page link, given its formatted number. */
  page: (page: string) => string;
  /** The range line, given the bold formatted range ("0" when empty) and total. */
  range: (range: ReactNode, total: ReactNode) => ReactNode;
}

export type PaginationProps = Omit<
  ComponentProps<typeof UiPagination>,
  "className" | "aria-label"
> & {
  className?: string;
  "aria-label": string;
  labels: PaginationLabels;
  variant?: "range" | "numbered";
  /** Compact range uses icon controls. Auto switches to compact at phone width. */
  size?: "auto" | "regular" | "compact";
  /** Body text uses tabular figures for counts paired with a noun. */
  rangeTypography?: "mono" | "body";
  /** The noun after the total in numbered pagination, in the number form the total takes. */
  itemLabel?: string;
};

export function Pagination({
  className,
  variant = "range",
  size = "auto",
  rangeTypography = "mono",
  labels,
  itemLabel,
  total,
  pageSize = 10,
  siblings = 1,
  boundaries = 1,
  children,
  ...props
}: PaginationProps) {
  const t = useTranslations();
  const { number: formatNumber } = useFormats();
  const siblingCount = normalizeWindowCount(siblings);
  const boundaryCount = normalizeWindowCount(boundaries);

  return (
    <UiPagination
      {...props}
      className={cx(styles.root, className)}
      data-variant={variant}
      data-size={size}
      data-range-typography={rangeTypography}
      total={total}
      pageSize={pageSize}
      siblings={siblingCount}
      boundaries={boundaryCount}
    >
      {children ??
        (({ page, pageCount }) => (
          <>
            {total !== undefined &&
              (variant === "range" ? (
                <p
                  className={styles.range}
                  aria-live="polite"
                  aria-atomic="true"
                >
                  {labels.range(
                    <b>
                      {total > 0
                        ? t("ui.primitives.pagination.range", {
                            from: formatNumber((page - 1) * pageSize + 1),
                            to: formatNumber(Math.min(page * pageSize, total)),
                          })
                        : formatNumber(0)}
                    </b>,
                    <b>{formatNumber(total)}</b>,
                  )}
                </p>
              ) : (
                <p className={styles.count}>
                  {itemLabel ? (
                    t.rich("ui.primitives.pagination.count", {
                      total: formatNumber(total),
                      label: itemLabel,
                      b: (chunks) => <b>{chunks}</b>,
                    })
                  ) : (
                    <b>{formatNumber(total)}</b>
                  )}
                </p>
              ))}
            {(pageCount > 1 || (variant === "numbered" && total !== 0)) && (
              <PaginationList>
                <PaginationItem>
                  <PaginationPrevious
                    label={labels.previous}
                    aria-label={labels.previousPage}
                  />
                </PaginationItem>
                {variant === "numbered" &&
                  visiblePages(
                    page,
                    pageCount,
                    siblingCount,
                    boundaryCount,
                  ).map((item) => (
                    <PaginationItem key={item}>
                      {typeof item === "number" ? (
                        <PaginationLink
                          page={item}
                          aria-label={labels.page(formatNumber(item))}
                        />
                      ) : (
                        <PaginationEllipsis />
                      )}
                    </PaginationItem>
                  ))}
                <PaginationItem>
                  <PaginationNext
                    label={labels.next}
                    aria-label={labels.nextPage}
                  />
                </PaginationItem>
              </PaginationList>
            )}
          </>
        ))}
    </UiPagination>
  );
}

// Keep only the current neighbors and edge pages. ui-sdk shifts its window at the ends.
function visiblePages(
  page: number,
  pageCount: number,
  siblings: number,
  boundaries: number,
): PaginationRangeItem[] {
  const items: PaginationRangeItem[] = [];
  const ranges = [
    { start: 1, end: Math.min(boundaries, pageCount) },
    {
      start: Math.max(1, page - siblings),
      end: Math.min(pageCount, page + siblings),
    },
    { start: Math.max(1, pageCount - boundaries + 1), end: pageCount },
  ];
  let last = 0;
  for (const { start, end } of ranges) {
    if (start > end || end <= last) continue;
    if (last > 0 && start - last > 1) {
      items.push(start <= page ? "ellipsis-start" : "ellipsis-end");
    }
    for (let number = Math.max(last + 1, start); number <= end; number += 1) {
      items.push(number);
    }
    last = end;
  }
  return items;
}

export type PaginationListProps = Omit<
  ComponentProps<typeof UiPaginationList>,
  "className"
> & { className?: string };

export function PaginationList({ className, ...props }: PaginationListProps) {
  return <UiPaginationList {...props} className={cx(styles.list, className)} />;
}

export type PaginationItemProps = Omit<
  ComponentProps<typeof UiPaginationItem>,
  "className"
> & { className?: string };

export function PaginationItem({ className, ...props }: PaginationItemProps) {
  return <UiPaginationItem {...props} className={cx(styles.item, className)} />;
}

export type PaginationLinkProps = Omit<
  ComponentProps<typeof UiPaginationLink>,
  "className"
> & { className?: string };

export function PaginationLink({
  className,
  page,
  children,
  ...props
}: PaginationLinkProps) {
  const { number: formatNumber } = useFormats();
  return (
    <UiPaginationLink
      {...props}
      className={cx(styles.link, className)}
      page={page}
    >
      {children ?? formatNumber(page)}
    </UiPaginationLink>
  );
}

export type PaginationPreviousProps = Omit<
  ComponentProps<typeof UiPaginationPrevious>,
  "className"
> & {
  className?: string;
  /** The visible text beside the chevron, when there are no children. */
  label?: string;
};

export function PaginationPrevious({
  className,
  label,
  children,
  ...props
}: PaginationPreviousProps) {
  return (
    <UiPaginationPrevious {...props} className={cx(styles.step, className)}>
      {children ?? (
        <>
          <span className={styles.stepLabel}>{label}</span>
          <Icon icon={ChevronLeft} className={styles.stepIcon} />
        </>
      )}
    </UiPaginationPrevious>
  );
}

export type PaginationNextProps = Omit<
  ComponentProps<typeof UiPaginationNext>,
  "className"
> & {
  className?: string;
  /** The visible text beside the chevron, when there are no children. */
  label?: string;
};

export function PaginationNext({
  className,
  label,
  children,
  ...props
}: PaginationNextProps) {
  return (
    <UiPaginationNext {...props} className={cx(styles.step, className)}>
      {children ?? (
        <>
          <span className={styles.stepLabel}>{label}</span>
          <Icon icon={ChevronRight} className={styles.stepIcon} />
        </>
      )}
    </UiPaginationNext>
  );
}

export type PaginationEllipsisProps = Omit<
  ComponentProps<typeof UiPaginationEllipsis>,
  "className"
> & { className?: string };

export function PaginationEllipsis({
  className,
  ...props
}: PaginationEllipsisProps) {
  return (
    <UiPaginationEllipsis
      {...props}
      className={cx(styles.ellipsis, className)}
    />
  );
}
