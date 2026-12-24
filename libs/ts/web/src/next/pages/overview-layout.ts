import type { PageWidget, WidgetControls } from "@lorebay/ui/widget-grid";

import type { SpaceLayoutWidget } from "../../api/layouts";
import { overviewWidgetCode, overviewWidgets } from "../../widgets";

type Widgets = readonly SpaceLayoutWidget[];

const pageSizes = { s: "S", m: "M", l: "L" } as const;
const savedSizes = { S: "s", M: "m", L: "l" } as const;

const pageId = (widget: SpaceLayoutWidget, index: number) =>
  widget.instance_id ?? `${widget.kind}-${String(index)}`;

export function drawnWidget(kind: string, released: ReadonlySet<string>) {
  const definition = overviewWidgets[kind];
  return definition && released.has(definition.surface)
    ? definition
    : undefined;
}

function pageSize({ kind, size }: SpaceLayoutWidget) {
  const sizes = overviewWidgets[kind]?.sizes;
  return pageSizes[
    !sizes || sizes.includes(size) ? size : (sizes.at(-1) ?? size)
  ];
}

/** The widgets the page draws, as the page and its editor hold them. */
export function pageWidgets(
  widgets: Widgets,
  released: ReadonlySet<string>,
): PageWidget[] {
  return widgets.flatMap((widget, index) => {
    const definition = drawnWidget(widget.kind, released);
    if (!definition) return [];
    const item = { id: pageId(widget, index), kind: definition.view };
    return [{ ...item, size: pageSize(widget) }];
  });
}

/** Offers a widget's editor only the sizes the page can draw it at. */
export function overviewControls({
  kind,
}: PageWidget): WidgetControls | undefined {
  const sizes = overviewWidgets[overviewWidgetCode(kind) ?? ""]?.sizes;
  if (!sizes) return undefined;
  return { sizes: sizes.map((size) => pageSizes[size]), removable: true };
}

/** One draft item as a save sends it; `base` is the layout the draft started from. */
function sent(item: PageWidget, over: Widgets, base: Widgets) {
  const kind = overviewWidgetCode(item.kind) ?? item.kind;
  const before = base.find(
    (widget, index) => pageId(widget, index) === item.id,
  );
  // A size the page can't draw is drawn smaller; unless resized here, it goes back as saved.
  const size =
    before && pageSize(before) === item.size
      ? before.size
      : savedSizes[item.size];
  const held = over.some(
    (widget) => widget.instance_id === item.id && widget.kind === kind,
  );
  return { instance_id: held ? item.id : undefined, kind, size };
}

/** Lays the draft over a layout: widgets the page doesn't draw keep their places, added ones go last. */
export function mergeLayout(
  over: Widgets,
  base: Widgets,
  draft: readonly PageWidget[],
  released: ReadonlySet<string>,
) {
  const next = draft.map((item) => sent(item, over, base));
  return [
    ...over.flatMap(({ instance_id, kind, size }) =>
      drawnWidget(kind, released)
        ? next.splice(0, 1)
        : [{ instance_id: instance_id ?? undefined, kind, size }],
    ),
    ...next,
  ];
}

function template(
  id: string,
  name: string,
  description: string,
  ...widgets: [kind: string, size: SpaceLayoutWidget["size"]][]
) {
  return {
    id,
    name,
    description,
    widgets: widgets.map(([kind, size]) => ({ instance_id: null, kind, size })),
  };
}

// The server's templates, whole, so a save keeps the widgets this page doesn't draw.
export const overviewTemplates = [
  template(
    "balanced",
    "Balanced",
    "For a space with any purpose",
    ["goals", "m"],
    ["deadlines", "s"],
    ["waiting_on_people", "m"],
    ["since_you_looked", "s"],
    ["at_work_now", "m"],
    ["feed", "s"],
  ),
  template(
    "operations",
    "Operations",
    "Run standing goals",
    ["at_work_now", "l"],
    ["goals", "m"],
    ["returned_and_failed", "s"],
    ["agent_spend", "m"],
    ["latest_results", "s"],
  ),
  template(
    "knowledge_hub",
    "Knowledge hub",
    "Curate guidance people rely on",
    ["knowledge_health", "l"],
    ["waiting_on_people", "m"],
    ["feed", "s"],
    ["pinned", "m"],
    ["latest_results", "s"],
  ),
  template(
    "showcase",
    "Showcase",
    "Show what the space delivered",
    ["latest_results", "l"],
    ["goals", "m"],
    ["deadlines", "s"],
    ["feed", "l"],
  ),
];

// By the view's kind, in the order the gallery lists them.
const gallery = {
  waiting: [
    "Waiting on people",
    "Attention",
    "Open requests by the person who can answer.",
  ],
  agents: ["At work now", "Agents", "What this space’s agents are working on."],
  results: ["Latest results", "Outcomes", "What this space has delivered."],
  deadlines: [
    "Deadlines",
    "Attention",
    "Request deadlines in the next four weeks.",
  ],
  changes: [
    "Since you looked",
    "Catch-up",
    "Changes you have yet to see in this space.",
  ],
  feed: ["Feed", "Catch-up", "The newest changes in this space."],
  pinned: ["Pinned", "Shortcuts", "Places the leads want this space to find."],
} as const;

const questions = {
  Attention: "What is waiting on me?",
  Agents: "What are my agents doing?",
  Outcomes: "Are my goals getting done?",
  "Catch-up": "What changed while I was away?",
  Shortcuts: "Where do I go next?",
};

/** What the editor's gallery and templates offer on this server. */
export function overviewCatalog(released: ReadonlySet<string>) {
  const offered = Object.entries(gallery).filter(([view]) =>
    drawnWidget(overviewWidgetCode(view) ?? "", released),
  );
  return {
    widgetOrder: offered.map(([view]) => view),
    groups: Object.entries(questions).map(([group, question]) => ({
      id: group,
      title: group,
      question,
      widgets: offered.flatMap(([id, [title, of, description]]) =>
        of === group
          ? [{ id, title, description, defaultSize: "S" as const }]
          : [],
      ),
    })),
    templates: overviewTemplates.map(({ widgets, ...shown }) => ({
      ...shown,
      items: pageWidgets(widgets, released).map((item) => ({
        ...item,
        id: `${shown.id}-${item.id}`,
      })),
    })),
  };
}
