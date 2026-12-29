import type { Translate } from "@lorebay/ui/messages";
import { LatestResults } from "@lorebay/ui/latest-results";
import { Pinned } from "@lorebay/ui/pinned";
import { Files, Pin, type LucideIcon } from "lucide-react";

import type { Surface } from "./api/discovery";
import { listSpaceFiles } from "./api/files";
import { listSpacePins } from "./api/pins";
import type { WidgetKind } from "./views/home/home-page/catalog";

export interface FilesWidget {
  readonly name: string;
  readonly icon?: LucideIcon;
  readonly loading?: boolean;
  readonly onOpen?: () => void;
  readonly onRetry?: () => void;
}

export type WidgetId = "latest" | "pinned";

export interface FilesWidgetDefinition<
  Read = typeof listSpaceFiles | typeof listSpacePins,
  View = typeof LatestResults | typeof Pinned,
> extends FilesWidget {
  readonly surface: Surface;
  readonly read: Read;
  readonly view: View;
  readonly icon: LucideIcon;
  readonly seeAll?: string;
}

export const widgets = {
  latest: {
    surface: "files_page",
    read: listSpaceFiles,
    view: LatestResults,
    icon: Files,
  },
  pinned: {
    surface: "pins",
    read: listSpacePins,
    view: Pinned,
    icon: Pin,
  },
} as const satisfies {
  latest: Omit<
    FilesWidgetDefinition<typeof listSpaceFiles, typeof LatestResults>,
    "name"
  >;
  pinned: Omit<
    FilesWidgetDefinition<typeof listSpacePins, typeof Pinned>,
    "name"
  >;
};

export function widgetName(t: Translate, id: WidgetId): string {
  const names = {
    latest: "web.spaces.widgets.latestResults",
    pinned: "web.spaces.widgets.pinned",
  } as const;
  return t(names[id]);
}

export const homeSourceNames = [
  "waiting",
  "seen",
  "feed",
  "agents",
  "results",
  "done",
] as const;

/** A read that fills Home widgets; each is made at most once per page. */
export type HomeSource = (typeof homeSourceNames)[number];

export interface HomeWidgetDefinition {
  readonly view: WidgetKind;
  readonly surface: Surface;
  /** Absent while nothing serves the widget's data; it is then not offered or drawn. */
  readonly source?: HomeSource;
}

export const overviewSourceNames = [
  "goals",
  "waiting",
  "tasks",
  "members",
  "results",
  "seen",
  "feed",
  "pins",
  "returned",
  "spend",
] as const;

/** A read that fills Overview widgets; each is made at most once per page. */
export type OverviewSource = (typeof overviewSourceNames)[number];

export interface OverviewWidgetDefinition {
  readonly view: string;
  readonly surface: Surface;
  readonly parentSurface?: Surface;
  readonly sources: readonly OverviewSource[];
  /** A widget saved at another size is drawn at the last of these. */
  readonly sizes: readonly ("s" | "m" | "l")[];
}

const everySize = ["s", "m", "l"] as const;

/** The layout's widget codes the Overview can draw; it leaves out any other. */
export const overviewWidgets: Readonly<
  Record<string, OverviewWidgetDefinition>
> = {
  goals: {
    view: "goals",
    surface: "space_pages",
    sources: ["goals"],
    sizes: everySize,
  },
  waiting_on_people: {
    view: "waiting",
    surface: "space_pages",
    sources: ["waiting"],
    sizes: everySize,
  },
  at_work_now: {
    view: "agents",
    surface: "space_pages",
    sources: ["tasks", "members"],
    sizes: everySize,
  },
  latest_results: {
    view: "results",
    surface: "files_page",
    sources: ["results"],
    sizes: everySize,
  },
  returned_and_failed: {
    view: "returned",
    surface: "returned_failed",
    parentSurface: "figures",
    sources: ["returned"],
    sizes: everySize,
  },
  agent_spend: {
    view: "spend",
    surface: "figures",
    sources: ["spend"],
    sizes: ["s", "m"],
  },
  since_you_looked: {
    view: "changes",
    surface: "seen_state",
    sources: ["seen"],
    sizes: ["s"],
  },
  feed: {
    view: "feed",
    surface: "feed",
    sources: ["feed"],
    sizes: everySize,
  },
  deadlines: {
    view: "deadlines",
    surface: "space_pages",
    sources: ["waiting"],
    sizes: ["s", "m"],
  },
  pinned: {
    view: "pinned",
    surface: "pins",
    sources: ["pins"],
    sizes: everySize,
  },
};

const overviewCodes = new Map(
  Object.entries(overviewWidgets).map(([code, { view }]) => [view, code]),
);

export function overviewWidgetCode(view: string): string | undefined {
  return overviewCodes.get(view);
}

export function overviewWidgetReleased(
  { surface, parentSurface }: OverviewWidgetDefinition,
  released: ReadonlySet<string>,
): boolean {
  return (
    released.has(surface) && (!parentSurface || released.has(parentSurface))
  );
}

// The counts read's kinds, in the order Since you looked draws them.
/** The view's name for each kind of change the Web API counts. */
export const changeIds = {
  goal_updates: "goal",
  results: "result",
  answers: "answer",
  knowledge: "knowledge",
  people_and_live_views: "people-and-live-views",
};

export const changeKinds = Object.keys(changeIds);

/** The only mapping between the Web API's widget codes and the view's kinds. */
export const homeWidgets: Readonly<Record<string, HomeWidgetDefinition>> = {
  waiting_on_you: { view: "waiting", surface: "inbox", source: "waiting" },
  asked_by_you: { view: "asked", surface: "inbox" },
  this_week: { view: "week", surface: "inbox", source: "waiting" },
  my_goals: { view: "goals", surface: "space_pages" },
  done_lately: { view: "done", surface: "figures", source: "done" },
  latest_results: {
    view: "results",
    surface: "files_page",
    source: "results",
  },
  my_agents: { view: "agents", surface: "my_agents", source: "agents" },
  live_now: { view: "live", surface: "live_view" },
  agent_spend: { view: "spend", surface: "figures" },
  since_you_looked: { view: "changes", surface: "seen_state", source: "seen" },
  feed: { view: "feed", surface: "feed", source: "feed" },
  knowledge_to_review: {
    view: "knowledge",
    surface: "inbox",
    source: "waiting",
  },
  pinned: { view: "pinned", surface: "pins" },
  get_started: { view: "start", surface: "home" },
  connected_tools: { view: "tools", surface: "my_agents", source: "agents" },
};

const codes = new Map(
  Object.entries(homeWidgets).map(([code, { view }]) => [view, code]),
);

export function homeWidgetCode(view: string): string | undefined {
  return codes.get(view as WidgetKind);
}

/** Whether Home offers and draws a view's kind on this server. */
export function homeWidgetServed(
  view: string,
  released: ReadonlySet<string>,
): boolean {
  const code = homeWidgetCode(view);
  const definition = code === undefined ? undefined : homeWidgets[code];
  return Boolean(definition?.source && released.has(definition.surface));
}
