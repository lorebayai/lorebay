"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { Tabs, TabsList, TabsPanel, TabsTab } from "@ui-sdk/react/tabs";
import { ChevronLeft, ChevronRight } from "lucide-react";
import type { ReactNode } from "react";
import { useTranslations } from "#translator";
import { useFormats } from "../../format";
import { Button } from "../../primitives/button";
import { partClassName } from "../../styles/part-class-name";
import { PageHeader, type PageHeaderProps } from "../page-header";
import styles from "./list-page.module.css";

export interface ListPagePagerLabels {
  /** The pager's accessible name. */
  pages: string;
  previous: string;
  next: string;
  /** The status line, given the formatted range, such as "1–50", and the formatted total. */
  range: (range: string, total: string) => string;
  /** The status line when the list has no items. */
  empty: string;
}

export interface ListPagePagination {
  /** One-based page number. */
  page: number;
  /** Positive number of items per page. */
  pageSize: number;
  total: number;
  onPageChange: (page: number) => void;
  labels: ListPagePagerLabels;
}

type BaseProps = Omit<PartProps<"section">, "title" | "children"> & {
  title: ReactNode;
  breadcrumb?: ReactNode;
  display?: ReactNode;
  actions?: ReactNode;
};

export type GroupedListPageProps = BaseProps & {
  variant?: "grouped";
  presets?: PageHeaderProps["presets"];
  filters?: ReactNode;
  compactFilters?: ReactNode;
  sort?: ReactNode;
} & (
    | {
        state?: "ready" | "filtered";
        children: ReactNode;
        pagination?: ListPagePagination;
        loadingLabel?: never;
      }
    | {
        state: "empty";
        pagination?: never;
        loadingLabel?: never;
        children: ReactNode;
      }
    | {
        state: "loading";
        pagination?: never;
        children: ReactNode;
        loadingLabel: string;
      }
  );

export interface ListPageTab {
  value: string;
  label: ReactNode;
  count: number;
  content: ReactNode;
}

export type TabbedListPageProps = BaseProps & {
  variant: "tabbed";
  search?: ReactNode;
  tabsLabel: string;
  tabs: readonly ListPageTab[];
  value?: string;
  defaultValue?: string;
  onValueChange?: (value: string) => void;
};

export type ListPageProps = GroupedListPageProps | TabbedListPageProps;

function Pager({
  page,
  pageSize,
  total,
  onPageChange,
  labels,
}: ListPagePagination) {
  const t = useTranslations();
  const { number } = useFormats();
  const lastPage = Math.max(1, Math.ceil(total / pageSize));
  const effectivePage = Math.min(Math.max(page, 1), lastPage);
  const first = number((effectivePage - 1) * pageSize + 1);
  const last = number(Math.min(effectivePage * pageSize, total));

  return (
    <nav className={styles.pager} aria-label={labels.pages}>
      <span className={styles.range} role="status">
        {total > 0
          ? labels.range(
              t("ui.patterns.listPage.range", { from: first, to: last }),
              number(total),
            )
          : labels.empty}
      </span>
      <div className={styles.pagerActions}>
        <Button
          type="button"
          size="sm"
          leadingIcon={ChevronLeft}
          disabled={effectivePage <= 1}
          onClick={() => {
            onPageChange(effectivePage - 1);
          }}
        >
          {labels.previous}
        </Button>
        <Button
          type="button"
          size="sm"
          trailingIcon={ChevronRight}
          disabled={effectivePage >= lastPage}
          onClick={() => {
            onPageChange(effectivePage + 1);
          }}
        >
          {labels.next}
        </Button>
      </div>
    </nav>
  );
}

function GroupedPage({
  variant,
  title,
  breadcrumb,
  display,
  actions,
  presets,
  filters,
  compactFilters,
  sort,
  children,
  render,
  className,
  ...stateAndProps
}: GroupedListPageProps) {
  const {
    state = "ready",
    pagination,
    loadingLabel,
    ...sectionProps
  } = stateAndProps;
  const headerActions =
    display != null || actions != null ? (
      <>
        {display}
        {actions}
      </>
    ) : undefined;
  const childrenForPage = (
    <>
      {breadcrumb != null && (
        <div className={styles.breadcrumb}>{breadcrumb}</div>
      )}
      <div className={styles.body}>
        <PageHeader
          variant="list"
          title={title}
          actions={headerActions}
          presets={state === "empty" ? undefined : presets}
        />
        {state !== "empty" &&
          (filters != null || sort != null || compactFilters != null) && (
            <div
              className={styles.tools}
              data-compact-filters={compactFilters != null ? "" : undefined}
            >
              {filters != null && (
                <div className={styles.filters}>{filters}</div>
              )}
              {sort != null && <div className={styles.sort}>{sort}</div>}
              {compactFilters != null && (
                <div className={styles.compactFilters}>{compactFilters}</div>
              )}
            </div>
          )}
        {state === "loading" ? (
          <div
            className={styles.content}
            role="status"
            aria-label={loadingLabel}
          >
            {children}
          </div>
        ) : (
          <div className={styles.content}>{children}</div>
        )}
        {pagination && (state === "ready" || state === "filtered") && (
          <Pager {...pagination} />
        )}
      </div>
    </>
  );
  return renderElement(
    "section",
    mergeProps(
      {
        className: partClassName(styles.page, className),
        "data-variant": variant ?? "grouped",
        "data-state": state,
        children: childrenForPage,
      },
      sectionProps,
    ),
    render,
  );
}

function TabbedPage({
  variant,
  title,
  breadcrumb,
  display,
  actions,
  search,
  tabsLabel,
  tabs,
  value,
  defaultValue,
  onValueChange,
  render,
  className,
  ...props
}: TabbedListPageProps) {
  const { number } = useFormats();
  const children = (
    <>
      {breadcrumb != null && (
        <div className={styles.breadcrumb}>{breadcrumb}</div>
      )}
      <div className={styles.body}>
        <header className={styles.tabbedHeader}>
          <h1 className={styles.title}>{title}</h1>
          {(search != null || display != null || actions != null) && (
            <div className={styles.tabbedActions}>
              {search != null && (
                <div className={styles.tabSearch}>{search}</div>
              )}
              {display}
              {actions}
            </div>
          )}
        </header>
        <Tabs
          value={value}
          defaultValue={defaultValue}
          onValueChange={(next) => {
            if (next != null) onValueChange?.(next);
          }}
        >
          <TabsList className={styles.tabs} aria-label={tabsLabel}>
            {tabs.map((tab) => (
              <TabsTab key={tab.value} value={tab.value} className={styles.tab}>
                {tab.label}
                <span className={styles.tabCount}>{number(tab.count)}</span>
              </TabsTab>
            ))}
          </TabsList>
          {tabs.map((tab) => (
            <TabsPanel
              key={tab.value}
              value={tab.value}
              className={styles.panel}
            >
              {tab.content}
            </TabsPanel>
          ))}
        </Tabs>
      </div>
    </>
  );
  return renderElement(
    "section",
    mergeProps(
      {
        className: partClassName(styles.page, className),
        "data-variant": variant,
        children,
      },
      props,
    ),
    render,
  );
}

export function ListPage(props: ListPageProps) {
  return props.variant === "tabbed" ? (
    <TabbedPage {...props} />
  ) : (
    <GroupedPage {...props} />
  );
}
