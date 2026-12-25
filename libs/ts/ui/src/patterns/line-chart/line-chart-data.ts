import type { Translate } from "../../../messages";
import type { FigureTableData } from "../figure";

export interface LineChartPoint {
  id: string;
  label: string;
  value: number;
  formattedValue?: string;
  /** The point's accessible name, in place of "<label>: <value>". */
  name?: string;
  /** Draws the point: solid for a counted reading, hollow for one that isn't. */
  mark?: "solid" | "hollow";
  /** ISO 8601 time that places the point on a time scale. */
  at?: string;
  /** Draws the point larger and above its neighbors; dense marks never thin it. */
  emphasis?: boolean;
}

export interface LineChartPace {
  value: number;
  label: string;
}

export interface LineChartReference extends LineChartPace {
  id: string;
  /** A faint reference sits behind the others, such as a starting baseline. */
  tone?: "faint";
}

export interface LineChartData {
  name: string;
  points: readonly LineChartPoint[];
  projection?: readonly LineChartPoint[];
  pace?: LineChartPace;
  span?: number;
  /** "time" places points, given in time order, by their `at`; `span` and `pace` assume index spacing. Spaces by index unless every point has a valid `at` and the times differ. */
  scale?: "index" | "time";
  nowLabel?: string;
  formatValue?: (value: number) => string;
  formatLabel?: (value: number) => string;
}

export interface LineChartTableOptions {
  dateColumn?: string;
  valueColumn?: string;
  paceColumn?: string;
}

// Points closer than a quarter of the average spacing spread evenly over their
// span, widened by up to that much toward each neighbor, so they keep their order.
function spreadTies(fractions: readonly number[]) {
  const reach = 1 / (fractions.length - 1) / 4;
  const spread = [...fractions];
  for (let start = 0, end = 0; start < fractions.length; start = end + 1) {
    end = start;
    while (
      (fractions[end + 1] ?? Number.POSITIVE_INFINITY) - (fractions[end] ?? 0) <
      reach
    ) {
      end += 1;
    }
    if (end === start) continue;
    const from = fractions[start] ?? 0;
    const to = fractions[end] ?? 0;
    const before = fractions[start - 1];
    const after = fractions[end + 1];
    const low =
      before === undefined ? from : from - Math.min((from - before) / 4, reach);
    const high =
      after === undefined ? to : to + Math.min((after - to) / 4, reach);
    for (let index = start; index <= end; index += 1) {
      spread[index] = low + ((high - low) * (index - start)) / (end - start);
    }
  }
  return spread;
}

function timeFractions(points: readonly LineChartPoint[]) {
  const times = points.map(({ at }) => (at ? Date.parse(at) : Number.NaN));
  const first = times[0] ?? Number.NaN;
  const last = times.at(-1) ?? Number.NaN;
  if (times.some(Number.isNaN) || !(last > first)) return undefined;
  return spreadTies(times.map((time) => (time - first) / (last - first)));
}

export function lineChartValues(
  {
    points,
    projection = [],
    pace,
    span,
    scale = "index",
    nowLabel,
    formatValue,
    formatLabel,
  }: LineChartData,
  defaults: {
    nowLabel: string;
    lowerNowLabel: string;
    lowercase?: boolean;
    formatValue: (value: number) => string;
  },
) {
  const resolvedNow = nowLabel ?? defaults.nowLabel;
  const resolvedFormat = formatValue ?? defaults.formatValue;
  const resolvedLabel = formatLabel ?? resolvedFormat;
  const latest = points.length - 1;
  const width = Math.max(1, latest + projection.length, span ?? 0);
  const times =
    scale === "time" ? timeFractions([...points, ...projection]) : undefined;
  const fractionAt = (index: number) =>
    times ? (times[index] ?? 0) : index / width;
  const paceAt = (index: number) => (pace?.value ?? 0) * fractionAt(index);
  const nowDetail =
    nowLabel === undefined
      ? defaults.lowerNowLabel
      : defaults.lowercase
        ? resolvedNow.charAt(0).toLowerCase() + resolvedNow.slice(1)
        : resolvedNow;
  const measuredLabel = (point: LineChartPoint, index: number) =>
    index === latest && nowDetail
      ? `${point.label} · ${nowDetail}`
      : point.label;
  const pointValue = (point: LineChartPoint) =>
    point.formattedValue ?? resolvedFormat(point.value);

  return {
    fractionAt,
    paceAt,
    nowLabel: resolvedNow,
    measuredLabel,
    pointValue,
    formatValue: resolvedFormat,
    formatLabel: resolvedLabel,
  };
}

export function lineChartTable(
  t: Translate,
  data: LineChartData,
  {
    dateColumn = t("ui.patterns.lineChart.dayColumn"),
    valueColumn = t("ui.patterns.lineChart.valueColumn"),
    paceColumn = t("ui.patterns.lineChart.paceColumn"),
  }: LineChartTableOptions = {},
): FigureTableData {
  const { measuredLabel, pointValue, formatLabel, paceAt } = lineChartValues(
    data,
    {
      nowLabel: t("ui.patterns.lineChart.today"),
      lowerNowLabel: t("ui.patterns.lineChart.todayLower"),
      formatValue: (value) => t("ui.patterns.lineChart.number", { value }),
    },
  );
  const { name, points, projection = [], pace } = data;

  return {
    caption: name,
    columns: [
      { id: "date", label: dateColumn },
      { id: "value", label: valueColumn, numeric: true },
      ...(pace ? [{ id: "pace", label: paceColumn, numeric: true }] : []),
    ],
    rows: [
      ...points.map((point, index) => ({
        id: point.id,
        cells: {
          date: measuredLabel(point, index),
          value: pointValue(point),
          ...(pace ? { pace: formatLabel(paceAt(index)) } : {}),
        },
      })),
      ...projection.map((point) => ({
        id: point.id,
        cells: {
          date: t("ui.patterns.lineChart.projected", { period: point.label }),
          value: pointValue(point),
        },
      })),
    ],
  };
}
