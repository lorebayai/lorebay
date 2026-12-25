"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import {
  Clock,
  RotateCw,
  Table as TableIcon,
  TriangleAlert,
} from "lucide-react";
import { useTranslations } from "#translator";
import {
  isValidElement,
  useCallback,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactElement,
  type ReactNode,
} from "react";
import type { Translate } from "../../../messages";
import { Icon } from "../../icon";
import { Button } from "../../primitives/button";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { cx } from "../../styles/cx";
import { InlineOverflow } from "../../styles/inline-overflow";
import styles from "./figure.module.css";

export interface FigureTableData {
  caption: string;
  columns: readonly { id: string; label: ReactNode; numeric?: boolean }[];
  rows: readonly { id: string; cells: Readonly<Record<string, ReactNode>> }[];
}

export type FigureState =
  | { kind: "ready" }
  | { kind: "loading"; shape?: "bars" | "rows" | "stat" }
  | { kind: "failed"; onRetry: () => void; retrying?: boolean }
  | { kind: "empty"; message?: ReactNode; illustration?: ReactNode }
  | { kind: "stale"; age: string; label?: string };

export interface FigureLabels {
  showTable: string;
  hideTable: string;
  loading: (title: string) => string;
  loaded: (title: string) => string;
  failed: (title: string) => string;
  retry: string;
  retrying: string;
  empty: string;
  updated: (age: string) => string;
}

export function figureLabels(t: Translate): FigureLabels {
  return {
    showTable: t("ui.patterns.figure.showTable"),
    hideTable: t("ui.patterns.figure.hideTable"),
    loading: (title) => t("ui.patterns.figure.loading", { title }),
    loaded: (title) => t("ui.patterns.figure.loaded", { title }),
    failed: (title) => t("ui.patterns.figure.failed", { title }),
    retry: t("ui.patterns.figure.retry"),
    retrying: t("ui.patterns.figure.retrying"),
    empty: t("ui.patterns.figure.empty"),
    updated: (age) => t("ui.patterns.figure.updated", { age }),
  };
}

export type FigureProps = Omit<
  PartProps<"figure">,
  "children" | "className"
> & {
  children?: ReactNode;
  className?: string;
  name: string;
  title?: string;
  takeaway?: ReactNode;
  continuation?: ReactNode;
  takeawayPosition?: "above" | "footnote";
  legend?: ReactNode;
  /** Data or a prebuilt table with its own caption and scrolling. */
  table?: FigureTableData | ReactElement;
  defaultTableOpen?: boolean;
  state?: FigureState;
  labels?: Partial<FigureLabels>;
};

function FigureTable({
  data,
  defaultOpen,
  labels,
}: {
  data: NonNullable<FigureProps["table"]>;
  defaultOpen: boolean;
  labels: FigureLabels;
}) {
  const prebuilt = isValidElement(data);
  const captionId = useId();
  const scrollRef = useRef<HTMLDivElement>(null);
  const tableRef = useRef<HTMLTableElement>(null);
  const [overflowing, setOverflowing] = useState(false);
  const measure = useCallback(() => {
    const scroll = scrollRef.current;
    setOverflowing(scroll != null && scroll.scrollWidth > scroll.clientWidth);
  }, []);

  useLayoutEffect(() => {
    const scroll = scrollRef.current;
    const table = tableRef.current;
    if (!scroll || !table) return;
    const observer = new ResizeObserver(measure);
    observer.observe(scroll);
    observer.observe(table);
    measure();
    return () => {
      observer.disconnect();
    };
  }, [measure, prebuilt]);

  return (
    <details className={styles.twin} open={defaultOpen} onToggle={measure}>
      <summary className={styles.summary}>
        <Icon icon={TableIcon} className={styles.smallIcon} />
        <span className={styles.showTable}>{labels.showTable}</span>
        <span className={styles.hideTable}>{labels.hideTable}</span>
      </summary>
      {prebuilt ? (
        data
      ) : (
        <div
          ref={scrollRef}
          className={styles.tableScroll}
          tabIndex={overflowing ? 0 : undefined}
          role={overflowing ? "region" : undefined}
          aria-labelledby={overflowing ? captionId : undefined}
        >
          <table ref={tableRef} className={styles.table}>
            <VisuallyHidden id={captionId} render={<caption />}>
              {data.caption}
            </VisuallyHidden>
            <thead>
              <tr>
                {data.columns.map(({ id, label, numeric }) => (
                  <th scope="col" key={id} data-numeric={numeric || undefined}>
                    {label}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {data.rows.map(({ id, cells }) => (
                <tr key={id}>
                  {data.columns.map(({ id: column, numeric }) => (
                    <td key={column} data-numeric={numeric || undefined}>
                      {cells[column]}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </details>
  );
}

function DraftBars() {
  return (
    <svg className={styles.draft} viewBox="0 0 56 30">
      <line x1="0" x2="56" y1="29.5" y2="29.5" />
      {[13, 23, 9, 18].map((height, index) => (
        <rect
          key={height}
          x={3.75 + index * 14}
          y={27 - height}
          width="8.5"
          height={height}
          rx="2"
        />
      ))}
    </svg>
  );
}

const skeletonBars = [
  styles.bar45,
  styles.bar70,
  styles.bar35,
  styles.bar60,
  styles.bar80,
  styles.bar50,
  styles.bar65,
];

function LoadingFigure({
  label,
  shape = "bars",
}: {
  label: string;
  shape?: "bars" | "rows" | "stat";
}) {
  return (
    <div className={styles.loading}>
      <VisuallyHidden role="status">{label}</VisuallyHidden>
      <div className={styles.bones} data-variant={shape} aria-hidden="true">
        <span className={styles.skeletonLead} />
        {shape === "rows" ? (
          ["first", "second", "third"].map((row) => (
            <div key={row} className={styles.skeletonRow}>
              <span />
              <div>
                <span />
                <span />
              </div>
            </div>
          ))
        ) : shape === "bars" ? (
          <div className={styles.skeletonBars}>
            {skeletonBars.map((bar) => (
              <span key={bar} className={bar} />
            ))}
          </div>
        ) : (
          <span className={styles.skeletonSecondary} />
        )}
        {shape !== "rows" && <span className={styles.skeletonTail} />}
      </div>
    </div>
  );
}

export function Figure({
  name,
  title = name.split(",")[0] ?? name,
  takeaway,
  continuation,
  takeawayPosition = "above",
  legend,
  table,
  defaultTableOpen = false,
  state = { kind: "ready" },
  labels,
  children,
  className,
  render,
  ...props
}: FigureProps) {
  const t = useTranslations();
  const text = { ...figureLabels(t), ...labels };
  const loaded = text.loaded(title);
  const id = useId();
  const statusRef = useRef<HTMLSpanElement>(null);
  const retryFocus = useRef(false);
  const ready = state.kind === "ready" || state.kind === "stale";
  const reserve = state.kind === "failed" && children != null;
  const hasTakeaway = takeaway != null || continuation != null;

  useLayoutEffect(() => {
    const status = statusRef.current;
    const next = status?.parentElement;
    if (!ready || !retryFocus.current || !next) return;
    const document = next.ownerDocument;
    if (document.activeElement === document.body) {
      next.focus({ preventScroll: true });
    }
    status.textContent = loaded;
    retryFocus.current = false;
  }, [ready, loaded]);

  const summary = hasTakeaway && (
    <div id={`${id}-takeaway`}>
      <InlineOverflow as="p" className={styles.takeaway}>
        <bdi>{takeaway}</bdi>
        {continuation != null && (
          <span className={styles.continuation}>
            {" "}
            <bdi>{continuation}</bdi>
          </span>
        )}
      </InlineOverflow>
    </div>
  );

  const content = (
    <div
      className={styles.content}
      inert={!ready}
      aria-hidden={ready ? undefined : true}
    >
      {takeawayPosition === "above" && summary}
      {legend}
      {children != null && <div className={styles.plot}>{children}</div>}
      {takeawayPosition === "footnote" && summary}
      {table && (
        <FigureTable
          data={table}
          defaultOpen={defaultTableOpen}
          labels={text}
        />
      )}
    </div>
  );

  return renderElement(
    "figure",
    mergeProps(
      {
        "aria-labelledby":
          ready && hasTakeaway ? `${id}-name ${id}-takeaway` : `${id}-name`,
        "aria-busy": state.kind === "loading" || undefined,
        className: cx(styles.figure, className),
        tabIndex: -1,
        "data-state": state.kind,
        "data-variant": takeawayPosition,
        "data-reserved": reserve || undefined,
        children: (
          <>
            <VisuallyHidden id={`${id}-name`}>{name}.</VisuallyHidden>
            <VisuallyHidden ref={statusRef} role="status" />
            {(ready || reserve) && content}
            {state.kind === "loading" && (
              <LoadingFigure label={text.loading(title)} shape={state.shape} />
            )}
            {state.kind === "failed" && (
              <div className={styles.failed}>
                <p>
                  <Icon icon={TriangleAlert} />
                  <InlineOverflow as="span" className={styles.failedCopy}>
                    {text.failed(title)}
                  </InlineOverflow>
                </p>
                <Button
                  className={styles.retry}
                  variant="secondary"
                  size="sm"
                  leadingIcon={RotateCw}
                  loading={state.retrying}
                  onClick={(event) => {
                    retryFocus.current =
                      event.currentTarget ===
                      event.currentTarget.ownerDocument.activeElement;
                    state.onRetry();
                  }}
                >
                  {state.retrying ? text.retrying : text.retry}
                </Button>
              </div>
            )}
            {state.kind === "empty" && (
              <div className={styles.empty}>
                {state.illustration !== false && (
                  <div aria-hidden="true">
                    {state.illustration ?? <DraftBars />}
                  </div>
                )}
                <p>{state.message ?? text.empty}</p>
              </div>
            )}
            {state.kind === "stale" && (
              <p className={styles.age}>
                <Icon icon={Clock} className={styles.smallIcon} />
                {state.label ?? text.updated(state.age)}
              </p>
            )}
          </>
        ),
      },
      props,
    ),
    render,
  );
}
