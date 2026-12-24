"use client";

import { useLocale, useTranslations } from "#translator";
import { HardDrive } from "lucide-react";
import type { ReactNode } from "react";
import { BarList, barListTable } from "../../../patterns/bar-list";
import { Figure } from "../../../patterns/figure";
import {
  LineChart,
  lineChartTable,
  type LineChartProps,
} from "../../../patterns/line-chart";
import {
  WidgetFrame,
  type WidgetFrameProps,
  type WidgetFrameSeeAll,
  type WidgetFrameState,
} from "../../../patterns/widget-frame";
import { Button } from "../../../primitives/button";
import { cx } from "../../../styles/cx";
import {
  StorageBar,
  formatStorage,
  isNearStorageLimit,
  storageLimitConsequence,
  storageShare,
  type StoragePart,
} from "../../files/storage-bar";
import styles from "./storage.module.css";

const partsName = "Storage by part";

export type StorageUsage = { usedGb: number; limitGb?: number };

export interface StorageBreakdown {
  /** The saved space selection these totals represent. An empty list represents the default selection. */
  spaceIds: readonly string[];
  label: string;
  /** Storage attributed to this selection, excluding the Other spaces row. */
  totalGb: number;
  parts: readonly StoragePart[];
}

/** A limit measures the whole namespace's storage. With no limit, only what the space stores is shown, when its breakdown is known. */
export function shownStorage(
  usage: StorageUsage | undefined,
  breakdown: StorageBreakdown | undefined,
) {
  return usage && usage.limitGb === undefined && breakdown
    ? {
        usage: { usedGb: breakdown.totalGb },
        parts: breakdown.parts.filter(({ id }) => id !== "other"),
      }
    : { usage, parts: breakdown?.parts };
}

export interface StorageWeek {
  id: string;
  label: string;
  gb: number;
}

export interface StorageProjection {
  recorded: readonly StorageWeek[];
  /** Future weeks start after the last recorded point. */
  projected: readonly StorageWeek[];
  perWeekGb: number;
  /** Formatted date when storage is projected to reach the limit. */
  atLimit?: string;
}

type StorageState = Exclude<WidgetFrameState, { kind: "empty" }>;
type StoragePendingState = Extract<
  WidgetFrameState,
  { kind: "loading" | "failed" }
>;

export type StorageProps = Omit<
  WidgetFrameProps,
  | "children"
  | "title"
  | "icon"
  | "state"
  | "seeAll"
  | "footer"
  | "loadingPlaceholder"
> & {
  orgName: string;
  breakdowns?: readonly StorageBreakdown[];
  projection?: StorageProjection;
  /** A fixed Space Overview or Files context takes precedence over saved scope. */
  spaceId?: string;
  /** The saved result scope is independent of the frame's scope controls. */
  scopeIds?: readonly string[];
  onTrimOlderVersions?: () => void;
  /** Nothing stored can be trimmed. */
  trimDisabled?: boolean;
  /** Drawn only with a limit. */
  limitLineEnd?: ReactNode;
  footer?: ReactNode;
  seeAll?:
    | Omit<Extract<WidgetFrameSeeAll, { href: string }>, "label">
    | Omit<Extract<WidgetFrameSeeAll, { onClick: () => void }>, "label">;
} & (
    | { state?: StorageState; usage: StorageUsage }
    | { state: StoragePendingState; usage?: StorageUsage }
  );

function PartsFigure({
  parts,
  limitGb,
}: {
  parts: readonly StoragePart[];
  limitGb?: number;
}) {
  const t = useTranslations();
  const locale = useLocale();
  const unit = (gb: number) => formatStorage(locale, gb, limitGb);
  const rows = parts.map(({ id, label, gb }) => ({ id, label, value: gb }));
  // BarList's default scale never drops below 1, which would shrink a small space's bars.
  const largestGb = Math.max(...parts.map(({ gb }) => gb));
  return (
    <Figure
      className={styles.chart}
      name={partsName}
      table={barListTable(t, rows, {
        caption: partsName,
        rowColumn: "Part",
        valueColumn: "Stored",
        unit,
      })}
    >
      <BarList name={partsName} rows={rows} unit={unit} max={largestGb} />
    </Figure>
  );
}

function ProjectionFigure({
  name,
  usedGb,
  limitGb,
  projection,
}: {
  name: string;
  usedGb: number;
  limitGb?: number;
  projection: StorageProjection;
}) {
  const t = useTranslations();
  const locale = useLocale();
  const { recorded, projected, atLimit, perWeekGb } = projection;
  const hasProjection = projected.length > 0;
  const format = (gb: number) => formatStorage(locale, gb, limitGb);
  const toPoint = ({ id, label, gb }: StorageWeek) => ({
    id,
    label,
    value: gb,
  });
  const chart: LineChartProps = {
    name,
    points: recorded.map(toPoint),
    projection: projected.map(toPoint),
    references:
      limitGb === undefined
        ? undefined
        : [
            {
              id: "stop",
              value: limitGb,
              label: `New files stop at ${formatStorage(locale, limitGb)}`,
            },
          ],
    formatValue: format,
    end: { value: format(usedGb), label: "stored now" },
  };

  return (
    <Figure
      className={styles.chart}
      name={`${name}, ${String(recorded.length)} weeks back${hasProjection ? ` and ${String(projected.length)} projected` : ""}`}
      title="Storage"
      takeaway={
        hasProjection && limitGb !== undefined && atLimit
          ? `Past ${formatStorage(locale, limitGb)} around ${atLimit}.`
          : undefined
      }
      continuation={
        hasProjection
          ? `Projected at ${perWeekGb < 0 ? "-" : ""}${formatStorage(locale, Math.abs(perWeekGb))} a week.`
          : undefined
      }
      legend={
        <p className={styles.legend}>
          <span>
            <i aria-hidden="true" />
            Stored
          </span>
          {hasProjection && (
            <span className={styles.projected}>
              <i aria-hidden="true" />
              Projected
            </span>
          )}
        </p>
      }
      table={lineChartTable(t, chart, {
        dateColumn: "Week",
        valueColumn: "Stored",
      })}
    >
      <LineChart {...chart} />
    </Figure>
  );
}

export function Storage({
  orgName,
  usage: given,
  breakdowns,
  projection,
  spaceId,
  scopeIds,
  onTrimOlderVersions,
  trimDisabled,
  limitLineEnd,
  footer,
  seeAll,
  size = "M",
  state,
  className,
  cardClassName,
  ...frameProps
}: StorageProps) {
  const t = useTranslations();
  const locale = useLocale();
  const pending = state?.kind === "loading" || state?.kind === "failed";
  const frameState =
    state?.kind === "stale"
      ? { ...state, label: state.label ?? `Figures updated ${state.age} ago` }
      : state;
  const selected = new Set(spaceId === undefined ? scopeIds : [spaceId]);
  const breakdown = breakdowns?.find(
    ({ spaceIds }) =>
      spaceIds.length === selected.size &&
      spaceIds.every((id) => selected.has(id)),
  );

  const { usage, parts } = shownStorage(given, breakdown);
  const { usedGb = 0, limitGb } = usage ?? {};
  const name = `Storage in ${limitGb === undefined && breakdown ? breakdown.label : orgName}`;
  const nearLimit = isNearStorageLimit(usedGb, limitGb);
  const detail = size !== "phone" && (size !== "S" || nearLimit);
  const showParts = detail && usedGb > 0 && !!parts?.length;
  const trend = size === "L" && projection && projection.recorded.length > 0;
  const stale = state?.kind === "stale";
  const main = usage && !pending && (
    <div className={styles.main}>
      {limitGb !== undefined && (
        <p className={styles.lead} dir="auto">
          {usedGb > 0 && usedGb >= limitGb
            ? "Full."
            : `${storageShare(t, usedGb, limitGb)} used.`}
          {breakdown && (
            <span className={styles.continuation}>
              {` ${breakdown.label} holds ${formatStorage(locale, breakdown.totalGb, limitGb)}.`}
            </span>
          )}
        </p>
      )}
      <StorageBar
        {...usage}
        parts={parts}
        partNames={!showParts}
        name={name}
        consequence={false}
        stale={stale}
      />
      {limitGb !== undefined && limitLineEnd}
      {showParts && <PartsFigure parts={parts} limitGb={limitGb} />}
      {nearLimit && (
        <p className={styles.consequence}>{storageLimitConsequence(t)}</p>
      )}
      {onTrimOlderVersions && (
        <div className={styles.actions}>
          <Button
            size={size === "phone" ? "touch" : "sm"}
            variant="secondary"
            disabled={trimDisabled}
            onClick={onTrimOlderVersions}
          >
            Trim older versions
          </Button>
        </div>
      )}
    </div>
  );

  return (
    <WidgetFrame
      {...frameProps}
      title="Storage"
      icon={HardDrive}
      size={size}
      state={frameState}
      seeAll={seeAll && { ...seeAll, label: "See all in Files" }}
      className={cx(styles.frame, className)}
      cardClassName={cx(pending && styles.pending, cardClassName)}
    >
      {main && trend ? (
        <div className={styles.withProjection}>
          {main}
          <ProjectionFigure
            name={name}
            usedGb={usage.usedGb}
            limitGb={usage.limitGb}
            projection={projection}
          />
        </div>
      ) : (
        main
      )}
      {footer}
    </WidgetFrame>
  );
}
