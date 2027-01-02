import type { Translate } from "@lorebay/ui/messages";
import {
  Activity,
  BookOpen,
  Bot,
  CalendarDays,
  CircleCheck,
  Coins,
  Hand,
  HardDrive,
  Image,
  Inbox,
  Link2,
  Newspaper,
  Pin,
  Plug,
  Radio,
  Target,
} from "lucide-react";
import type { LayoutItem, TemplateOption } from "./layout";

export const widgetIcons = {
  waiting: Hand,
  asked: Inbox,
  week: CalendarDays,
  goals: Target,
  done: CircleCheck,
  results: Image,
  agents: Bot,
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
      icon: widgetIcons.waiting,
    },
    asked: {
      title: t("web.home.catalog.widgets.asked.title"),
      icon: widgetIcons.asked,
    },
    week: {
      title: t("web.home.catalog.widgets.week.title"),
      icon: widgetIcons.week,
    },
    goals: {
      title: t("web.home.catalog.widgets.goals.title"),
      icon: widgetIcons.goals,
    },
    done: {
      title: t("web.home.catalog.widgets.done.title"),
      icon: widgetIcons.done,
    },
    results: {
      title: t("web.home.catalog.widgets.results.title"),
      icon: widgetIcons.results,
    },
    agents: {
      title: t("web.home.catalog.widgets.agents.title"),
      icon: widgetIcons.agents,
    },
    live: {
      title: t("web.home.catalog.widgets.live.title"),
      icon: widgetIcons.live,
    },
    spend: {
      title: t("web.home.catalog.widgets.spend.title"),
      icon: widgetIcons.spend,
    },
    changes: {
      title: t("web.home.catalog.widgets.changes.title"),
      icon: widgetIcons.changes,
    },
    feed: {
      title: t("web.home.catalog.widgets.feed.title"),
      icon: widgetIcons.feed,
    },
    knowledge: {
      title: t("web.home.catalog.widgets.knowledge.title"),
      icon: widgetIcons.knowledge,
    },
    pinned: {
      title: t("web.home.catalog.widgets.pinned.title"),
      icon: widgetIcons.pinned,
    },
    start: {
      title: t("web.home.catalog.widgets.start.title"),
      icon: widgetIcons.start,
    },
    tools: {
      title: t("web.home.catalog.widgets.tools.title"),
      icon: widgetIcons.tools,
    },
    "cant-open": {
      title: t("web.home.catalog.widgets.cantOpen.title"),
      icon: widgetIcons["cant-open"],
    },
    storage: {
      title: t("web.home.catalog.widgets.storage.title"),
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
  "storage",
];
export const takesSpaces = (kind: string) => !unscoped.includes(kind);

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
