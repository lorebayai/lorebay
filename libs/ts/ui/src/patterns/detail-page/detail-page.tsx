"use client";

import { Ellipsis } from "lucide-react";
import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { useTranslations } from "#translator";
import { Delayed } from "../../primitives/delayed";
import { IconButton } from "../../primitives/icon-button";
import { Menu, MenuContent, MenuTrigger } from "../../primitives/menu";
import { Skeleton } from "../../primitives/skeleton";
import { cx } from "../../styles/cx";
import styles from "./detail-page.module.css";

export interface DetailPageProps {
  /** The containing view chooses the facts placement. */
  variant?: "side-facts" | "facts-strip";
  breadcrumb?: ReactNode;
  loading?: boolean;
  loadingLabel?: string;
  title: string;
  tag?: ReactNode;
  status?: ReactNode;
  summary?: ReactNode;
  readingNote?: ReactNode;
  byline?: ReactNode;
  banner?: ReactNode;
  actions?: ReactNode;
  facts?: ReactNode;
  children?: ReactNode;
  className?: string;
}

export function DetailPage({
  variant = "side-facts",
  breadcrumb,
  loading = false,
  loadingLabel,
  title,
  tag,
  status,
  summary,
  readingNote,
  byline,
  banner,
  actions,
  facts,
  children,
  className,
}: DetailPageProps) {
  const t = useTranslations();
  const sideFacts = variant === "side-facts";

  return (
    <article className={cx(styles.page, className)} data-variant={variant}>
      {breadcrumb != null && (
        <div className={styles.breadcrumb}>{breadcrumb}</div>
      )}
      <div className={styles.body}>
        {loading ? (
          <div
            role="status"
            aria-label={loadingLabel ?? t("ui.patterns.detailPage.loading")}
          >
            <Delayed>
              <div className={styles.loading}>
                <Skeleton className={styles.loadingTitle} />
                <Skeleton className={styles.loadingStatus} />
                <Skeleton className={styles.loadingLine} />
                <Skeleton className={styles.loadingShortLine} />
              </div>
            </Delayed>
          </div>
        ) : (
          <div className={styles.record}>
            <header className={styles.header}>
              <div className={styles.titleRow}>
                <h1 className={styles.title}>{title}</h1>
                {tag != null && <div className={styles.tag}>{tag}</div>}
              </div>
              {status != null && <div className={styles.status}>{status}</div>}
              {summary != null && (
                <div className={styles.summary}>{summary}</div>
              )}
              {sideFacts && readingNote != null && (
                <div className={styles.readingNote}>{readingNote}</div>
              )}
              {byline != null && <div className={styles.byline}>{byline}</div>}
            </header>
            {!sideFacts && facts != null && (
              <div className={styles.factsStrip}>{facts}</div>
            )}
            {banner}
            {actions}
            <hr className={styles.rule} />
            <div className={cx(sideFacts && facts != null && styles.columns)}>
              <div className={styles.reading}>{children}</div>
              {sideFacts && facts != null && (
                <div className={styles.sideFacts}>{facts}</div>
              )}
            </div>
          </div>
        )}
      </div>
    </article>
  );
}

export interface DetailPageActionsProps {
  /** Controls shown inline, with equivalent MenuItems supplied in compactItems. */
  inline?: ReactNode;
  compactItems?: ReactNode;
  overflowItems: ReactNode;
  overflowLabel?: string;
}

export function DetailPageActions({
  inline,
  compactItems,
  overflowItems,
  overflowLabel,
}: DetailPageActionsProps) {
  const t = useTranslations();
  const actions = useRef<HTMLDivElement>(null);
  const [compact, setCompact] = useState(false);
  const hasCompactItems = compactItems != null;

  useLayoutEffect(() => {
    const element = actions.current;
    if (!element || !hasCompactItems) return;

    // ui-sdk registers every mounted menu item, including CSS-hidden items.
    const measure = () => {
      setCompact(
        getComputedStyle(element).getPropertyValue(
          "--detail-page-actions-compact",
        ) === "1",
      );
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, [hasCompactItems]);

  return (
    <div ref={actions} className={styles.actions}>
      {inline != null && (
        <div
          className={styles.inlineActions}
          data-collapsible={hasCompactItems || undefined}
        >
          {inline}
        </div>
      )}
      <Menu presentation="popover">
        <MenuTrigger
          render={
            <IconButton
              icon={Ellipsis}
              label={overflowLabel ?? t("ui.patterns.detailPage.moreActions")}
            />
          }
        />
        <MenuContent>
          {compact ? compactItems : null}
          {overflowItems}
        </MenuContent>
      </Menu>
    </div>
  );
}

export interface DetailPageFact {
  label: string;
  value: ReactNode;
}

export function DetailPageFacts({
  facts,
}: {
  facts: readonly DetailPageFact[];
}) {
  return (
    <dl className={styles.facts}>
      {facts.map(({ label, value }) => (
        <div key={label} className={styles.fact}>
          <dt>{label}</dt>
          <dd>{value}</dd>
        </div>
      ))}
    </dl>
  );
}
