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
import type { LayoutItem, TemplateOption } from "./edit";

const group = {
  attention: "What is waiting on me?",
  outcomes: "Are my goals getting done?",
  agents: "What are my agents doing?",
  changes: "What changed while I was away?",
  knowledge: "Is the knowledge I rely on sound?",
  shortcuts: "Where do I go next?",
  upkeep: "Is it sound and within its limits?",
};

export const catalog = {
  waiting: {
    title: "Waiting on you",
    group: group.attention,
    description: "Requests you can answer or review.",
    icon: Hand,
  },
  asked: {
    title: "Asked by you",
    group: group.attention,
    description: "Requests you and your agents sent.",
    icon: Inbox,
  },
  week: {
    title: "This week",
    group: group.attention,
    description: "Goals and requests due in the next seven days.",
    icon: CalendarDays,
  },
  goals: {
    title: "My goals",
    group: group.outcomes,
    description: "Your goals, with the ones in trouble first.",
    icon: Target,
  },
  done: {
    title: "Done lately",
    group: group.outcomes,
    description: "Goals reached and results accepted this week.",
    icon: CircleCheck,
  },
  results: {
    title: "Latest results",
    group: group.outcomes,
    description: "The latest results across your spaces.",
    icon: Folder,
  },
  agents: {
    title: "My agents",
    group: group.agents,
    description: "What your agents are doing and who needs an answer.",
    icon: Users,
  },
  live: {
    title: "Live now",
    group: group.agents,
    description: "Open a live view for work in progress.",
    icon: Radio,
  },
  spend: {
    title: "Agent spend",
    group: group.agents,
    description: "Spend reported by your agents.",
    icon: Coins,
  },
  changes: {
    title: "Since you looked",
    group: group.changes,
    description: "What changed in the spaces you follow.",
    icon: Activity,
  },
  feed: {
    title: "Feed",
    group: group.changes,
    description: "The newest activity from your spaces.",
    icon: Newspaper,
  },
  knowledge: {
    title: "Knowledge to review",
    group: group.knowledge,
    description: "Knowledge changes that need a review.",
    icon: BookOpen,
  },
  pinned: {
    title: "Pinned",
    group: group.shortcuts,
    description: "Goals, entries and live views you open often.",
    icon: Pin,
  },
  start: {
    title: "Get started",
    group: group.shortcuts,
    description: "Bring your agent or set a goal.",
    icon: Target,
  },
  tools: {
    title: "Connected tools",
    group: group.upkeep,
    description: "Agent sign-ins that need attention.",
    icon: Plug,
  },
  "cant-open": {
    title: "Can’t open",
    group: group.upkeep,
    description: "Files your agents couldn’t open.",
    icon: Link2,
  },
  storage: {
    title: "Storage",
    group: group.upkeep,
    description: "How much space your files use.",
    icon: HardDrive,
  },
};

export type WidgetKind = keyof typeof catalog;
export function widgetKind(kind: string): kind is WidgetKind {
  return Object.hasOwn(catalog, kind);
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

export const gallery = Object.entries(catalog).map(
  ([kind, { title, group, description }]) => ({
    kind,
    title,
    group,
    description,
  }),
);
export const widget = (
  kind: WidgetKind,
  size: LayoutItem["size"],
  id: string = kind,
): LayoutItem => ({ id, kind, size });
export const templates: readonly TemplateOption[] = [
  {
    id: "balanced",
    name: "Balanced",
    job: "A bit of everything",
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
    name: "Decide",
    job: "Focus on answers",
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
    name: "Lead goals",
    job: "Track goals and budget",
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
    name: "Run agents",
    job: "Watch your agents work",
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
    name: "Follow along",
    job: "Catch up at a glance",
    items: [
      widget("changes", "L"),
      widget("results", "M"),
      widget("week", "S"),
      widget("done", "L"),
    ],
  },
];
