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

const isolate = (text: string) => `\u2068${text}\u2069`;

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
  const partsName = t("ui.fileWidgets.storage.byPart");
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
        rowColumn: t("ui.fileWidgets.storage.partColumn"),
        valueColumn: t("ui.fileWidgets.storage.stored"),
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
              label: t("ui.fileWidgets.storage.newFilesStopAt", {
                amount: formatStorage(locale, limitGb),
              }),
            },
          ],
    formatValue: format,
    end: {
      value: format(usedGb),
      label: t("ui.fileWidgets.storage.storedNow"),
    },
  };

  return (
    <Figure
      className={styles.chart}
      name={
        hasProjection
          ? t("ui.fileWidgets.storage.projectionNameWithFuture", {
              name,
              weeks: recorded.length,
              projected: projected.length,
            })
          : t("ui.fileWidgets.storage.projectionName", {
              name,
              weeks: recorded.length,
            })
      }
      title={t("ui.fileWidgets.storage.title")}
      takeaway={
        hasProjection && limitGb !== undefined && atLimit
          ? t("ui.fileWidgets.storage.pastLimitAround", {
              limit: formatStorage(locale, limitGb),
              date: atLimit,
            })
          : undefined
      }
      continuation={
        hasProjection
          ? t("ui.fileWidgets.storage.projectedPerWeek", {
              amount: `${perWeekGb < 0 ? "-" : ""}${formatStorage(locale, Math.abs(perWeekGb))}`,
            })
          : undefined
      }
      legend={
        <p className={styles.legend}>
          <span>
            <i aria-hidden="true" />
            {t("ui.fileWidgets.storage.stored")}
          </span>
          {hasProjection && (
            <span className={styles.projected}>
              <i aria-hidden="true" />
              {t("ui.fileWidgets.storage.projected")}
            </span>
          )}
        </p>
      }
      table={lineChartTable(t, chart, {
        dateColumn: t("ui.fileWidgets.storage.weekColumn"),
        valueColumn: t("ui.fileWidgets.storage.stored"),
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
      ? {
          ...state,
          label:
            state.label ??
            t("ui.fileWidgets.storage.updatedAgo", { age: state.age }),
        }
      : state;
  const selected = new Set(spaceId === undefined ? scopeIds : [spaceId]);
  const breakdown = breakdowns?.find(
    ({ spaceIds }) =>
      spaceIds.length === selected.size &&
      spaceIds.every((id) => selected.has(id)),
  );

  const { usage, parts } = shownStorage(given, breakdown);
  const { usedGb = 0, limitGb } = usage ?? {};
  const name = t("ui.fileWidgets.storage.inPlace", {
    place: isolate(
      limitGb === undefined && breakdown ? breakdown.label : orgName,
    ),
  });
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
            ? t("ui.fileWidgets.storage.full")
            : t("ui.fileWidgets.storage.shareUsed", {
                share: storageShare(t, usedGb, limitGb),
              })}
          {breakdown && (
            <span className={styles.continuation}>
              {" "}
              {t.rich("ui.fileWidgets.storage.placeHolds", {
                place: breakdown.label,
                amount: formatStorage(locale, breakdown.totalGb, limitGb),
                v: (chunks) => <bdi>{chunks}</bdi>,
              })}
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
            {t("ui.fileWidgets.storage.trimOlderVersions")}
          </Button>
        </div>
      )}
    </div>
  );

  return (
    <WidgetFrame
      {...frameProps}
      title={t("ui.fileWidgets.storage.title")}
      icon={HardDrive}
      size={size}
      state={frameState}
      seeAll={
        seeAll && {
          ...seeAll,
          label: t("ui.fileWidgets.evidenceForChecks.seeAllInFiles"),
        }
      }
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
