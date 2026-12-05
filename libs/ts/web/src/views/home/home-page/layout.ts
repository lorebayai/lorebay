import type { LayoutItem } from "./edit";

const tracksByTemplate: Readonly<Record<string, readonly [number, number]>> = {
  balanced: [1, 1],
  lead: [1, 1.18],
  decide: [1.18, 1],
  follow: [1.18, 1],
  run: [1, 1],
  first: [0.88, 1],
  setup: [1.18, 1],
};
const balancedOrder = [
  "waiting",
  "goals",
  "agents",
  "changes",
  "week",
  "results",
  "cant-open",
];

export function balance(items: readonly LayoutItem[]) {
  return [...items].sort(
    (a, b) => balancedOrder.indexOf(a.kind) - balancedOrder.indexOf(b.kind),
  );
}

export function widgetLanes(
  items: readonly LayoutItem[],
  template: string,
  quiet = false,
  viewer = false,
) {
  const viewerFollow = template === "follow" && viewer;
  const pairedLane = ["lead", "decide", "follow"].includes(template);
  const left = (_item: LayoutItem, index: number) => {
    if (viewerFollow && index < 4) return index !== 1;
    if (template === "run" && index < 5)
      return index === 0 || index === 1 || index === 4;
    return pairedLane && index < 5
      ? index === 0 || index === 3
      : index % 2 === 0;
  };
  const columns = [
    items.filter(left),
    items.filter((item, index) => !left(item, index)),
  ];
  const widths =
    quiet && template === "balanced"
      ? [0.9, 1.1]
      : viewerFollow
        ? [1.42, 1]
        : (tracksByTemplate[template] ?? tracksByTemplate.balanced ?? [1, 1]);
  return {
    columns,
    tracks: widths.map((width) => `minmax(0, ${String(width)}fr)`).join(" "),
  };
}
