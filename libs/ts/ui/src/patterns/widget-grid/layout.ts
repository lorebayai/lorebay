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

export type PageWidget = {
  id: string;
  kind: string;
  size: WidgetGridItem["size"];
};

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
