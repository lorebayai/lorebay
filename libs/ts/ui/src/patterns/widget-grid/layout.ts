import type { WidgetFrameDesktopSize } from "../widget-frame";

export interface WidgetGridItem {
  key: string;
  id: string;
  size: WidgetFrameDesktopSize;
  scope?: readonly string[];
}

export type WidgetGridItemInput = Omit<WidgetGridItem, "key">;

export interface WidgetGridTemplate {
  id: string;
  name: string;
  items: readonly WidgetGridItemInput[];
}

export interface WidgetGridValue {
  items: readonly WidgetGridItem[];
  templateId?: string;
  /** Caller-owned version of the saved layout. */
  revision?: number | string;
}

export const widgetSizes = ["S", "M", "L"] as const;

const spans = { S: 1, M: 2, L: 3 } as const;

export function packRows(items: readonly WidgetGridItem[], columns: number) {
  const rows: WidgetGridItem[][] = [];
  let row: WidgetGridItem[] = [];
  let remaining = columns;
  for (const item of items) {
    const span = Math.min(spans[item.size], columns);
    if (span > remaining) {
      rows.push(row);
      row = [];
      remaining = columns;
    }
    row.push(item);
    remaining -= span;
  }
  if (row.length) rows.push(row);
  return rows;
}

/** Promotions move the complete desktop row and preserve the size of each widget. */
export function promoteWidgetRow(
  items: readonly WidgetGridItem[],
  key: string,
): readonly WidgetGridItem[] {
  const rows = packRows(items, 3);
  const index = rows.findIndex((row) => row.some((item) => item.key === key));
  const [row] = index < 0 ? [] : rows.splice(index, 1);
  const first = row?.find((item) => item.key === key);
  return first && row
    ? [first, ...row.filter((item) => item.key !== key), ...rows.flat()]
    : items;
}

export function placeWidgets(
  items: readonly WidgetGridItem[],
  columns: number,
  isHidden: (item: WidgetGridItem) => boolean,
) {
  const placement = new Map<
    string,
    { row: number; column: number; span: number }
  >();
  const gaps: { row: number; column: number; span: number }[] = [];
  let row = 0;
  for (const packed of packRows(items, columns)) {
    const visible = packed.filter((item) => !isHidden(item));
    if (!visible.length) continue;
    row++;
    let column = 1;
    const missing = visible.length !== packed.length;
    const free =
      columns -
      visible.reduce(
        (used, item) => used + Math.min(spans[item.size], columns),
        0,
      );
    for (const [index, item] of visible.entries()) {
      const span =
        Math.min(spans[item.size], columns) +
        (missing && index === visible.length - 1 ? free : 0);
      placement.set(item.key, { row, column, span });
      column += span;
    }
    if (column <= columns)
      gaps.push({ row, column, span: columns + 1 - column });
  }
  return { placement, gaps };
}

export function moveWidget<T>(items: readonly T[], from: number, to: number) {
  const next = items.slice();
  const [item] = next.splice(from, 1);
  if (item !== undefined) next.splice(to, 0, item);
  return next;
}

export function restoreWidgetPosition(
  items: readonly WidgetGridItem[],
  order: readonly string[],
  key: string,
) {
  const original = order.indexOf(key);
  const current = items.findIndex((item) => item.key === key);
  if (original < 0 || current < 0) return items;
  const surviving = new Map(items.map((item, index) => [item.key, index]));
  const previousKeys = order.slice(0, original);
  const followingKeys = order.slice(original + 1);
  if (
    previousKeys.every((id) => (surviving.get(id) ?? -1) < current) &&
    followingKeys.every((id) => (surviving.get(id) ?? items.length) > current)
  )
    return items;

  const next = followingKeys.find((id) => surviving.has(id));
  const previous = previousKeys.findLast((id) => surviving.has(id));
  const nextPosition = next == null ? undefined : surviving.get(next);
  const previousPosition =
    previous == null ? undefined : surviving.get(previous);
  const destination =
    nextPosition != null
      ? nextPosition - Number(current < nextPosition)
      : previousPosition != null
        ? previousPosition + Number(current > previousPosition)
        : Math.min(original, items.length - 1);
  return moveWidget(items, current, destination);
}

export function templateChanges(
  items: readonly WidgetGridItem[],
  template: WidgetGridTemplate,
) {
  const remaining = items.map((item, index) => ({ item, index }));
  const order: number[] = [];
  let changes = 0;
  for (const target of template.items) {
    const match = remaining.findIndex(({ item }) => item.id === target.id);
    const [found] = match < 0 ? [] : remaining.splice(match, 1);
    if (!found) {
      changes++;
      continue;
    }
    const { item, index } = found;
    order.push(index);
    if (target.size !== item.size) changes++;
    const targetScope = new Set(target.scope);
    const itemScope = new Set(item.scope);
    if (
      targetScope.size !== itemScope.size ||
      [...itemScope].some((id) => !targetScope.has(id))
    )
      changes++;
  }
  const lengths: number[] = [];
  for (const [position, index] of order.entries()) {
    const smaller = order
      .slice(0, position)
      .map((other, previous) => (other < index ? (lengths[previous] ?? 0) : 0));
    lengths.push(1 + Math.max(0, ...smaller));
  }
  return changes + remaining.length + order.length - Math.max(0, ...lengths);
}
