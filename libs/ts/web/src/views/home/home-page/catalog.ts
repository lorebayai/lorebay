import type { Translate } from "@lorebay/ui/messages";
import {
  Activity,
  BookOpen,
  CalendarDays,
  CircleCheck,
  Coins,
  Folder,
  Hand,
  HardDrive,
  Inbox,
  Link2,
  Newspaper,
  Pin,
  Plug,
  Radio,
  Target,
  Users,
} from "lucide-react";
import type { LayoutItem, TemplateOption } from "./layout";

export type WidgetGroup =
  | "attention"
  | "outcomes"
  | "agents"
  | "changes"
  | "knowledge"
  | "shortcuts"
  | "upkeep";

export function groupQuestion(t: Translate, group: WidgetGroup): string {
  switch (group) {
    case "attention":
      return t("web.home.catalog.groups.attention");
    case "outcomes":
      return t("web.home.catalog.groups.outcomes");
    case "agents":
      return t("web.home.catalog.groups.agents");
    case "changes":
      return t("web.home.catalog.groups.changes");
    case "knowledge":
      return t("web.home.catalog.groups.knowledge");
    case "shortcuts":
      return t("web.home.catalog.groups.shortcuts");
    case "upkeep":
      return t("web.home.catalog.groups.upkeep");
  }
}

export function groupName(t: Translate, group: WidgetGroup): string {
  switch (group) {
    case "attention":
      return t("web.home.catalog.groupNames.attention");
    case "outcomes":
      return t("web.home.catalog.groupNames.outcomes");
    case "agents":
      return t("web.home.catalog.groupNames.agents");
    case "changes":
      return t("web.home.catalog.groupNames.changes");
    case "knowledge":
      return t("web.home.catalog.groupNames.knowledge");
    case "shortcuts":
      return t("web.home.catalog.groupNames.shortcuts");
    case "upkeep":
      return t("web.home.catalog.groupNames.upkeep");
  }
}

export const widgetIcons = {
  waiting: Hand,
  asked: Inbox,
  week: CalendarDays,
  goals: Target,
  done: CircleCheck,
  results: Folder,
  agents: Users,
  live: Radio,
  spend: Coins,
  changes: Activity,
  feed: Newspaper,
  knowledge: BookOpen,
  pinned: Pin,
  start: Target,
  tools: Plug,
  "cant-open": Link2,
  storage: HardDrive,
};

export type WidgetKind = keyof typeof widgetIcons;

export function catalog(t: Translate) {
  return {
    waiting: {
      title: t("web.home.catalog.widgets.waiting.title"),
      group: "attention" as const,
      description: t("web.home.catalog.widgets.waiting.description"),
      icon: widgetIcons.waiting,
    },
    asked: {
      title: t("web.home.catalog.widgets.asked.title"),
      group: "attention" as const,
      description: t("web.home.catalog.widgets.asked.description"),
      icon: widgetIcons.asked,
    },
    week: {
      title: t("web.home.catalog.widgets.week.title"),
      group: "attention" as const,
      description: t("web.home.catalog.widgets.week.description"),
      icon: widgetIcons.week,
    },
    goals: {
      title: t("web.home.catalog.widgets.goals.title"),
      group: "outcomes" as const,
      description: t("web.home.catalog.widgets.goals.description"),
      icon: widgetIcons.goals,
    },
    done: {
      title: t("web.home.catalog.widgets.done.title"),
      group: "outcomes" as const,
      description: t("web.home.catalog.widgets.done.description"),
      icon: widgetIcons.done,
    },
    results: {
      title: t("web.home.catalog.widgets.results.title"),
      group: "outcomes" as const,
      description: t("web.home.catalog.widgets.results.description"),
      icon: widgetIcons.results,
    },
    agents: {
      title: t("web.home.catalog.widgets.agents.title"),
      group: "agents" as const,
      description: t("web.home.catalog.widgets.agents.description"),
      icon: widgetIcons.agents,
    },
    live: {
      title: t("web.home.catalog.widgets.live.title"),
      group: "agents" as const,
      description: t("web.home.catalog.widgets.live.description"),
      icon: widgetIcons.live,
    },
    spend: {
      title: t("web.home.catalog.widgets.spend.title"),
      group: "agents" as const,
      description: t("web.home.catalog.widgets.spend.description"),
      icon: widgetIcons.spend,
    },
    changes: {
      title: t("web.home.catalog.widgets.changes.title"),
      group: "changes" as const,
      description: t("web.home.catalog.widgets.changes.description"),
      icon: widgetIcons.changes,
    },
    feed: {
      title: t("web.home.catalog.widgets.feed.title"),
      group: "changes" as const,
      description: t("web.home.catalog.widgets.feed.description"),
      icon: widgetIcons.feed,
    },
    knowledge: {
      title: t("web.home.catalog.widgets.knowledge.title"),
      group: "knowledge" as const,
      description: t("web.home.catalog.widgets.knowledge.description"),
      icon: widgetIcons.knowledge,
    },
    pinned: {
      title: t("web.home.catalog.widgets.pinned.title"),
      group: "shortcuts" as const,
      description: t("web.home.catalog.widgets.pinned.description"),
      icon: widgetIcons.pinned,
    },
    start: {
      title: t("web.home.catalog.widgets.start.title"),
      group: "shortcuts" as const,
      description: t("web.home.catalog.widgets.start.description"),
      icon: widgetIcons.start,
    },
    tools: {
      title: t("web.home.catalog.widgets.tools.title"),
      group: "upkeep" as const,
      description: t("web.home.catalog.widgets.tools.description"),
      icon: widgetIcons.tools,
    },
    "cant-open": {
      title: t("web.home.catalog.widgets.cantOpen.title"),
      group: "upkeep" as const,
      description: t("web.home.catalog.widgets.cantOpen.description"),
      icon: widgetIcons["cant-open"],
    },
    storage: {
      title: t("web.home.catalog.widgets.storage.title"),
      group: "upkeep" as const,
      description: t("web.home.catalog.widgets.storage.description"),
      icon: widgetIcons.storage,
    },
  };
}

export function widgetKind(kind: string): kind is WidgetKind {
  return Object.hasOwn(widgetIcons, kind);
}

// The server refuses a space filter on these.
const unscoped: readonly string[] = [
  "results",
  "tools",
  "start",
  "pinned",
  "spend",
];
export const takesSpaces = (kind: string) => !unscoped.includes(kind);

export function gallery(t: Translate) {
  return Object.entries(catalog(t)).map(
    ([kind, { title, group, description }]) => ({
      kind,
      title,
      group,
      description,
    }),
  );
}

export const widget = (
  kind: WidgetKind,
  size: LayoutItem["size"],
  id: string = kind,
): LayoutItem => ({ id, kind, size });

export const templateItems: readonly {
  id: "balanced" | "decide" | "lead" | "run" | "follow";
  items: readonly LayoutItem[];
}[] = [
  {
    id: "balanced",
    items: [
      widget("waiting", "M"),
      widget("goals", "M"),
      widget("agents", "M"),
      widget("changes", "S"),
      widget("week", "S"),
      widget("results", "S"),
    ],
  },
  {
    id: "decide",
    items: [
      widget("waiting", "L"),
      widget("week", "M"),
      widget("changes", "S"),
      widget("asked", "M"),
      widget("results", "S"),
    ],
  },
  {
    id: "lead",
    items: [
      widget("goals", "L"),
      widget("waiting", "M"),
      widget("changes", "S"),
      widget("spend", "M"),
      widget("done", "S"),
    ],
  },
  {
    id: "run",
    items: [
      widget("agents", "L"),
      widget("live", "M"),
      widget("waiting", "S"),
      widget("results", "M"),
      widget("spend", "S"),
    ],
  },
  {
    id: "follow",
    items: [
      widget("changes", "L"),
      widget("results", "M"),
      widget("week", "S"),
      widget("done", "L"),
    ],
  },
];

function templateCopy(t: Translate, id: (typeof templateItems)[number]["id"]) {
  switch (id) {
    case "balanced":
      return {
        name: t("web.home.catalog.templates.balanced.name"),
        job: t("web.home.catalog.templates.balanced.job"),
      };
    case "decide":
      return {
        name: t("web.home.catalog.templates.decide.name"),
        job: t("web.home.catalog.templates.decide.job"),
      };
    case "lead":
      return {
        name: t("web.home.catalog.templates.lead.name"),
        job: t("web.home.catalog.templates.lead.job"),
      };
    case "run":
      return {
        name: t("web.home.catalog.templates.run.name"),
        job: t("web.home.catalog.templates.run.job"),
      };
    case "follow":
      return {
        name: t("web.home.catalog.templates.follow.name"),
        job: t("web.home.catalog.templates.follow.job"),
      };
  }
}

export function templates(t: Translate): readonly TemplateOption[] {
  return templateItems.map(({ id, items }) => ({
    id,
    ...templateCopy(t, id),
    items,
  }));
}
