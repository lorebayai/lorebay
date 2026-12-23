import type {
  FileKind,
  FileThumbnailPreview,
} from "@lorebay/ui/file-thumbnail";

import type { Ask } from "../task-page/model";

export const groupNames = {
  waiting: "Waiting on people",
  review: "To review",
  failed: "Failed or quiet",
  returned: "Returned",
  working: "Working",
  planned: "Planned",
  done: "Done",
  canceled: "Canceled",
} as const;

export type TaskGroup = keyof typeof groupNames;
export type TaskStatus =
  | "waiting"
  | "to review"
  | "failed"
  | "quiet"
  | "returned"
  | "working"
  | "planned"
  | "delivered"
  | "accepted"
  | "declined"
  | "done"
  | "canceled";

export const order = Object.keys(groupNames) as TaskGroup[];
export type TaskResultBinding = {
  spaceId: string;
  taskId: string;
  taskKey: string;
  version: number;
};

export type Task = {
  id: string;
  spaceId: string;
  key: string;
  title: string;
  reason: string;
  agent: string;
  sponsor: string;
  group: TaskGroup;
  status: TaskStatus;
  goal?: string;
  goalId?: string;
  href?: string;
  agentInfo?: { harness?: string; tint?: 1 | 2 | 3 };
  mayReview?: boolean;
  mayAccept?: boolean;
  goalLabel?: string;
  checkpoint?: {
    headline: string;
    updatedMinutes: number;
    updatedAge: string;
    elapsed: string;
  };
  cover?: FileThumbnailPreview | null;
  facts?: readonly { label: string; value: string }[];
  waiter?: string;
  waiterId?: string;
  ask?: string;
  requests?: readonly Ask[];
  age?: string;
  minutes?: number;
  result?: string;
  deliveredOn?: string;
  titleParts?: readonly { text: string; lang?: string }[];
  steps?: string;
  burst?: boolean;
  origin?: "planned" | "started";
  incomplete?: boolean;
  reviewTag?: string;
  passedOn?: string;
  requestAssignment?: string;
  version?: number;
  reviewActor?: string;
  reviewReason?: string;
  canceledBy?: string;
  canceledReason?: string;
  canceledAt?: number;
  blocker?: string;
  sponsorQuestion?: string;
  ownAgentAcceptance?: boolean;
  /** A finished result the reader hasn't opened, kept in view with Done. */
  unopened?: boolean;
  /** Finished before the days Done keeps a task. */
  pastDone?: boolean;
};

export function resultKind(
  file?: string,
): Extract<FileKind, "sheet" | "deck" | "document"> {
  if (file?.endsWith(".xlsx")) return "sheet";
  if (file?.endsWith(".pptx")) return "deck";
  return "document";
}
