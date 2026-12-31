import type { Translate } from "@lorebay/ui/messages";
import type { PageWidget, WidgetControls } from "@lorebay/ui/widget-grid";

import type { SpaceLayoutWidget } from "../../api/layouts";
import {
  overviewWidgetCode,
  overviewWidgetReleased,
  overviewWidgets,
} from "../../widgets";

type Widgets = readonly SpaceLayoutWidget[];

const pageSizes = { s: "S", m: "M", l: "L" } as const;
const savedSizes = { S: "s", M: "m", L: "l" } as const;

const pageId = (widget: SpaceLayoutWidget, index: number) =>
  widget.instance_id ?? `${widget.kind}-${String(index)}`;

export function drawnWidget(kind: string, released: ReadonlySet<string>) {
  const definition = overviewWidgets[kind];
  return definition && overviewWidgetReleased(definition, released)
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

function operationsWidgets(released: ReadonlySet<string>): SpaceLayoutWidget[] {
  const figures = released.has("figures");
  const returned = figures && released.has("returned_failed");
  const feed = released.has("feed");
  const files = released.has("files_page");
  const item = (kind: string, size: SpaceLayoutWidget["size"]) => ({
    instance_id: null,
    kind,
    size,
  });
  const out = [item("at_work_now", "l")];
  let feedUsed = false;
  if (returned) out.push(item("goals", "m"), item("returned_and_failed", "s"));
  else if (figures && feed) {
    out.push(item("goals", "m"), item("feed", "s"));
    feedUsed = true;
  } else if (!figures && files) {
    out.push(item("goals", "m"), item("latest_results", "s"));
  } else out.push(item("goals", "l"));
  if (figures) {
    out.push(item("agent_spend", "m"));
    if (files) out.push(item("latest_results", "s"));
    else if (feed && !feedUsed) out.push(item("feed", "s"));
    else out.push(item("deadlines", "s"));
  }
  return out;
}

function goalPushWidgets(released: ReadonlySet<string>): SpaceLayoutWidget[] {
  const figures = released.has("figures");
  const feed = released.has("feed");
  const seen = released.has("seen_state");
  const files = released.has("files_page");
  const item = (kind: string, size: SpaceLayoutWidget["size"]) => ({
    instance_id: null,
    kind,
    size,
  });
  const out = [item("goals", "l")];
  if (seen)
    out.push(item("waiting_on_people", "m"), item("since_you_looked", "s"));
  else out.push(item("waiting_on_people", "l"));
  out.push(
    item("deadlines", "m"),
    figures
      ? item("agent_spend", "s")
      : feed
        ? item("feed", "s")
        : item("at_work_now", "s"),
  );
  if (files) out.push(item("latest_results", "l"));
  return out;
}

function templateWidgets(
  code: string,
  widgets: SpaceLayoutWidget[],
  released: ReadonlySet<string>,
): SpaceLayoutWidget[] {
  if (code === "operations") return operationsWidgets(released);
  if (code === "goal_push") return goalPushWidgets(released);
  return widgets;
}

function template(
  id: string,
  nameKey: Parameters<Translate>[0],
  descriptionKey: Parameters<Translate>[0],
  ...widgets: [kind: string, size: SpaceLayoutWidget["size"]][]
) {
  return {
    id,
    nameKey,
    descriptionKey,
    widgets: widgets.map(([kind, size]) => ({ instance_id: null, kind, size })),
  };
}

const baseTemplates = [
  template(
    "balanced",
    "web.spaceOverview.layout.templateBalancedName",
    "web.spaceOverview.layout.templateBalancedDescription",
    ["goals", "m"],
    ["deadlines", "s"],
    ["waiting_on_people", "m"],
    ["since_you_looked", "s"],
    ["at_work_now", "m"],
    ["feed", "s"],
  ),
  template(
    "goal_push",
    "web.spaceOverview.layout.templateGoalPushName",
    "web.spaceOverview.layout.templateGoalPushDescription",
    ["goals", "l"],
    ["waiting_on_people", "m"],
    ["since_you_looked", "s"],
    ["deadlines", "m"],
    ["agent_spend", "s"],
    ["latest_results", "l"],
  ),
  template(
    "operations",
    "web.spaceOverview.layout.templateOperationsName",
    "web.spaceOverview.layout.templateOperationsDescription",
    ["at_work_now", "l"],
    ["goals", "m"],
    ["returned_and_failed", "s"],
    ["agent_spend", "m"],
    ["latest_results", "s"],
  ),
  template(
    "knowledge_hub",
    "web.spaceOverview.layout.templateKnowledgeHubName",
    "web.spaceOverview.layout.templateKnowledgeHubDescription",
    ["knowledge_health", "l"],
    ["waiting_on_people", "m"],
    ["feed", "s"],
    ["pinned", "m"],
    ["latest_results", "s"],
  ),
  template(
    "showcase",
    "web.spaceOverview.layout.templateShowcaseName",
    "web.spaceOverview.layout.templateShowcaseDescription",
    ["latest_results", "l"],
    ["goals", "m"],
    ["deadlines", "s"],
    ["feed", "l"],
  ),
];

export function overviewTemplates(released: ReadonlySet<string>) {
  return baseTemplates.map((entry) => ({
    ...entry,
    widgets: templateWidgets(entry.id, entry.widgets, released),
  }));
}

// By the view's kind, in the order the gallery lists them.
const gallery = [
  [
    "goals",
    "web.spaceOverview.client.goals",
    "outcomes",
    "web.spaceOverview.layout.galleryGoalsDescription",
  ],
  [
    "waiting",
    "web.spaceOverview.client.waitingOnPeople",
    "attention",
    "web.spaceOverview.layout.galleryWaitingDescription",
  ],
  [
    "agents",
    "web.spaceOverview.client.atWorkNow",
    "agents",
    "web.spaceOverview.layout.galleryAgentsDescription",
  ],
  [
    "spend",
    "web.spaceOverview.client.agentSpend",
    "agents",
    "web.spaceOverview.layout.gallerySpendDescription",
  ],
  [
    "results",
    "web.spaceOverview.client.latestResults",
    "outcomes",
    "web.spaceOverview.layout.galleryResultsDescription",
  ],
  [
    "returned",
    "web.spaceOverview.client.returnedAndFailed",
    "outcomes",
    "web.spaceOverview.layout.galleryReturnedDescription",
  ],
  [
    "deadlines",
    "web.spaceOverview.client.deadlines",
    "attention",
    "web.spaceOverview.layout.galleryDeadlinesDescription",
  ],
  [
    "changes",
    "web.spaceOverview.client.sinceYouLooked",
    "catchUp",
    "web.spaceOverview.layout.galleryChangesDescription",
  ],
  [
    "feed",
    "web.spaceOverview.client.feed",
    "catchUp",
    "web.spaceOverview.layout.galleryFeedDescription",
  ],
  [
    "pinned",
    "web.spaceOverview.client.pinned",
    "shortcuts",
    "web.spaceOverview.layout.galleryPinnedDescription",
  ],
  [
    "knowledgeHealth",
    "web.spaceOverview.client.knowledgeHealth",
    "knowledge",
    "web.spaceOverview.layout.galleryKnowledgeHealthDescription",
  ],
] as const;

const groups = [
  [
    "attention",
    "web.spaceOverview.layout.groupAttentionTitle",
    "web.spaceOverview.layout.groupAttentionQuestion",
  ],
  [
    "agents",
    "web.spaceOverview.layout.groupAgentsTitle",
    "web.spaceOverview.layout.groupAgentsQuestion",
  ],
  [
    "outcomes",
    "web.spaceOverview.layout.groupOutcomesTitle",
    "web.spaceOverview.layout.groupOutcomesQuestion",
  ],
  [
    "catchUp",
    "web.spaceOverview.layout.groupCatchUpTitle",
    "web.spaceOverview.layout.groupCatchUpQuestion",
  ],
  [
    "knowledge",
    "web.spaceOverview.layout.groupKnowledgeTitle",
    "web.spaceOverview.layout.groupKnowledgeQuestion",
  ],
  [
    "shortcuts",
    "web.spaceOverview.layout.groupShortcutsTitle",
    "web.spaceOverview.layout.groupShortcutsQuestion",
  ],
] as const;

/** What the editor's gallery and templates offer on this server. */
export function overviewCatalog(t: Translate, released: ReadonlySet<string>) {
  const offered = gallery.filter(([view]) =>
    drawnWidget(overviewWidgetCode(view) ?? "", released),
  );
  return {
    widgetOrder: offered.map(([view]) => view),
    groups: groups.map(([id, titleKey, questionKey]) => ({
      id,
      title: t(titleKey),
      question: t(questionKey),
      widgets: offered.flatMap(([widgetId, title, of, description]) =>
        of === id
          ? [
              {
                id: widgetId,
                title: t(title),
                description: t(description),
                defaultSize: "S" as const,
              },
            ]
          : [],
      ),
    })),
    templates: overviewTemplates(released).map(
      ({ id, nameKey, descriptionKey, widgets }) => ({
        id,
        name: t(nameKey),
        description: t(descriptionKey),
        items: pageWidgets(widgets, released).map((item) => ({
          ...item,
          id: `${id}-${item.id}`,
        })),
      }),
    ),
  };
}
