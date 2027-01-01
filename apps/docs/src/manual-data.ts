export type PartId = "start" | "use" | "connect" | "server" | "reference";

export interface ManualLink {
  label: string;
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

export const HOME_PRIMARY_LINKS: readonly ManualLink[] = [
  { label: "Connect your AI", to: "/start/first-hour/invite-an-agent" },
  {
    label: "My agent can\u2019t connect",
    to: "/start/first-hour/troubleshooting",
  },
];

export const HOME_TOPICS: readonly ManualLink[] = [
  { label: "Knowledge", to: "/use/work/knowledge" },
  { label: "Files", to: "/use/work/files" },
  { label: "Run your own server", to: "/server" },
  { label: "For developers", to: "/reference" },
];

export const PART_CONFIG: Record<PartId, PartConfig> = {
  start: {
    kind: "steps",
    stepsCategoryId: "first-hour",
    nonStepIds: ["start/first-hour/troubleshooting"],
  },
  use: {
    kind: "groups",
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
