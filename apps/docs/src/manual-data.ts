export type PartId = "start" | "use" | "connect" | "server" | "reference";

export interface ManualLink {
  labelId: string;
  defaultLabel: string;
  to: string;
}

export type PartConfig =
  | {
      kind: "steps";
      stepsCategoryId: string;
      nonStepIds: readonly string[];
    }
  | {
      kind: "groups";
      startHereId?: string;
    };

export const PART_INDEX_DOC_IDS: Record<string, PartId> = {
  "start/index": "start",
  "use/index": "use",
  "connect/index": "connect",
  "server/index": "server",
  "reference/index": "reference",
};

// TODO(#2742): Add "Add people to your team" once its page lands.
export const HOME_PRIMARY_LINKS: readonly ManualLink[] = [
  {
    labelId: "manual.home.primary.connectAi",
    defaultLabel: "Connect your AI",
    to: "/start/first-hour/invite-an-agent",
  },
  {
    labelId: "manual.home.primary.agentCantConnect",
    defaultLabel: "My agent can\u2019t connect",
    to: "/start/first-hour/troubleshooting",
  },
];

// TODO(#2741): Add Spaces, Goals, Tasks, and Inbox once those pages land.
// TODO(#2742): Add Your account once its page lands.
// TODO(#2744): Add Your plan once its page lands.
export const HOME_TOPICS: readonly ManualLink[] = [
  {
    labelId: "manual.home.topic.knowledge",
    defaultLabel: "Knowledge",
    to: "/use/work/knowledge",
  },
  {
    labelId: "manual.home.topic.files",
    defaultLabel: "Files",
    to: "/use/work/files",
  },
  {
    labelId: "manual.home.topic.server",
    defaultLabel: "Run your own server",
    to: "/server",
  },
  {
    labelId: "manual.home.topic.developers",
    defaultLabel: "For developers",
    to: "/reference",
  },
];

export const PART_CONFIG: Record<PartId, PartConfig> = {
  start: {
    kind: "steps",
    stepsCategoryId: "first-hour",
    nonStepIds: ["start/first-hour/troubleshooting"],
  },
  use: {
    kind: "groups",
    // TODO(#2741): Change to "use/work/spaces" once Make a space lands.
    startHereId: "use/work/knowledge",
  },
  connect: {
    kind: "groups",
  },
  server: {
    kind: "groups",
  },
  reference: {
    kind: "groups",
  },
};
