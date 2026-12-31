import type {
  BoundRequestAuthority,
  BoundResultAuthority,
} from "../../requests/step-up/model";
import type { InboxOperation } from "../../../../api/requests";
import type {
  BoundTaskResult,
  QuestionBinding,
} from "../../tasks/task-page/model";
import type { GoalConfirmation } from "../../../../api/goal-confirmation";
import type { DecisionDetails } from "../../requests/request";
import type { Request } from "../../requests/request";

import {
  type GoalRoad,
  type Chapter,
  type ChapterEvent,
  type Check,
  type Milestone,
  type PlanRevision,
  type PlanTask,
  type Thing,
} from "@lorebay/ui/goal-live-road";
export * from "@lorebay/ui/goal-live-road";

type Achievement = NonNullable<Request["achievement"]>;
export interface ConfirmationEvidence extends Achievement {
  revision?: number;
  preview?: GoalConfirmation;
  checks: readonly (Achievement["checks"][number] & {
    needsOwnerPass?: boolean;
  })[];
}

/** One request that waits on the reader. */
export interface Ask {
  goalId: string;
  id: string;
  who: string;
  /** What follows the name, when the request says what it does. */
  verb?: "asks" | "asks to pay" | "reports done";
  age: string;
  short: string;
  title: string;
  line: string;
  figure?: { value: string; label: string };
  act: "Review" | "Answer";
  chat?: "asking-agent" | "own-agent";
  /** The records it stands for. */
  about: readonly string[];
  barTitle?: string;
  answeredRecord?: { title: string; href: string };
  request: Request & { achievement?: ConfirmationEvidence };
  targetId?: string;
  requestHref?: string;
  taskResult?: BoundTaskResult;
  resultAuthority?: BoundResultAuthority;
  focusAuthority?: BoundRequestAuthority;
  waitsOn?: string;
  waitsOnId?: string;
  why?: string;
  fallback?: string;
}

export interface Decision {
  ask: Ask["id"];
  verb: string;
  answer: string;
  /** Only a picked option can be taken back. */
  picked?: boolean;
  optionId?: string;
  question?: QuestionBinding;
  operation?: InboxOperation;
  reason?: string;
  evidenceRevision?: string;
  details?: DecisionDetails;
}

export type ScopedThing = Thing & { spaceId: string; authorId?: string };
export type GoalHealth = "onTrack" | "offTrack";

export type GoalChapterEvent = ChapterEvent & {
  authorId?: string;
  detail?: { lead: string; excerpt: string } | { repeatsHeadline: true };
  health?: GoalHealth;
};

export type ScopedChapter = Omit<Chapter, "things" | "events"> & {
  events?: readonly GoalChapterEvent[];
  periodNumber?: number;
  checks?: readonly Check[];
  things: readonly ScopedThing[];
};

export type GoalDecisionScope = {
  organizationId: string;
  spaceId: string;
  goalId: string;
};

export interface Scene extends GoalRoad {
  decisionScope: GoalDecisionScope;
  chapters: readonly ScopedChapter[];
  spaceId: string;
  id: string;
  goal: string;
  key?: string;
  tone: "off" | "ok" | "done" | "new";
  status: string;
  why: string;
  agent: string;
  agentId?: string;
  agents?: readonly { name: string; sponsor: string; harness: string }[];
  sponsor: string;
  reader: string;
  readerId: string;
  owner?: string;
  role?: "owner" | "member" | "viewer";
  readerPresence?: string;
  since: string;
  due: string;
  round?: {
    number: number;
    cap?: number;
    age: string;
    nextUpdate: string;
    headline?: string;
    sponsor?: string;
  };
  plan?: PlanRevision;
  planTasks?: readonly PlanTask[];
  otherAsks?: readonly Ask[];
  unavailableRequests?: {
    state: "archived" | "removed" | "moved";
    records: Readonly<
      Partial<Record<string, "approval" | "question" | "review" | "work">>
    >;
    asker?: string;
    latestWork?: string;
  };
  pursuitPrompt?: {
    href: string;
    connected: boolean;
    words?: string;
    connectHref?: string;
  };
  pursuit?: "unassigned" | "paused" | "released";
  availabilityAction?: { href: string };
  liveHref: string;
  goalHref: string;
  spaceHref: string;
  stopHref?: string;
  keptVersion?: boolean;
  unassigned?: boolean;
  finishLabel?: string;
  finishException?: string;
  finishDecision?: string;
  surface?:
    | "loading"
    | "missing"
    | "offline"
    | "read-only"
    | "moved"
    | "archived"
    | "removed"
    | "version-kept"
    | "version-expired";
  availabilityDetails?: {
    destination?: string;
    actor?: string;
    date?: string;
    currentVersion?: number;
    newerVersion?: number;
  };
  offlineWithData?: boolean;
  canonicalHref?: string;
  confirmation?: ConfirmationEvidence & {
    effects: readonly string[];
    reason?: string;
    href: string;
    request?: Ask;
  };
  termsVersion?: number;
  reopened?: { date: string; who: string; previousEnd: string };
  /** How many planned tasks stand behind the steps shown. */
  more: number;
  milestones: readonly Milestone[];
  asks: readonly Ask[];
  ended?: string;
  reported?: string;
  tasks: number;
}

export function allThings(scene: Scene): readonly Thing[] {
  return scene.chapters.flatMap(({ things }) => things);
}

export function findThing(scene: Scene, id: string): Thing | undefined {
  return allThings(scene).find(
    (thing) => thing.id === id || thing.aliases?.includes(id),
  );
}

/** An object, what it names, and what names it. */
export function linkedTo(scene: Scene, id: string): ReadonlySet<string> {
  const target = findThing(scene, id)?.id ?? id;
  const lit = new Set([target]);
  for (const item of [...allThings(scene), ...scene.steps]) {
    if (item.id === target) item.links?.forEach((link) => lit.add(link));
    if (item.links?.includes(target)) lit.add(item.id);
  }
  return lit;
}

export type TaskDestination =
  { kind: "record"; id: string; thing: Thing } | { kind: "step"; id: string };

export function planTaskDestination(
  scene: Scene,
  task: PlanTask,
): TaskDestination | undefined {
  const thing = findThing(scene, task.id);
  if (thing) return { kind: "record", id: thing.id, thing };
  if (scene.steps.some(({ id }) => id === task.id))
    return { kind: "step", id: task.id };
}

/** The openable tasks in the same milestone, or in the same chapter. */
export function siblings(
  scene: Scene,
  task: Thing,
): readonly TaskDestination[] {
  const inPlan = scene.planTasks?.find(
    ({ id }) => id === task.id || task.aliases?.includes(id),
  );
  if (inPlan?.milestone)
    return (scene.planTasks ?? []).flatMap((item) => {
      if (item.milestone !== inPlan.milestone) return [];
      const destination = planTaskDestination(scene, item);
      return destination ? [destination] : [];
    });
  const items =
    scene.chapters.find(({ things }) => things.some(({ id }) => id === task.id))
      ?.things ?? [];
  return items
    .filter(
      ({ kind, id }) =>
        id === task.id || ["working", "waiting", "stopped"].includes(kind),
    )
    .map((thing) => ({ kind: "record", id: thing.id, thing }));
}

export function checkOf(scene: Scene, id?: string): Check | undefined {
  return scene.checks.find((check) => check.id === id);
}
