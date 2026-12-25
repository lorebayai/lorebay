import type { Translate } from "../../../../messages";
import type { FileThumbnailPreview } from "../../files/file-thumbnail";

export type CheckState = "passed" | "says" | "failed" | "unchecked";

export interface Check {
  id: string;
  key: string;
  name: string;
  state: CheckState;
  /** The state in words, with who and when. */
  words: string;
  evidence?: { name: string; href: string; source: string };
  claimedBy?: string;
  decidedBy?: string;
  viewerDecides?: boolean;
  reset?: string;
}

export type ThingKind =
  | "decided"
  | "dead-end"
  | "checked"
  | "made"
  | "stopped"
  | "working"
  | "waiting";

/** One record on the canvas. */
export interface Thing {
  id: string;
  aliases?: readonly string[];
  href?: string;
  requestId?: string;
  requestGroup?: "waiting" | "answered";
  answeredDate?: string;
  run?: readonly {
    title: string;
    when: string;
    state: "done" | "live" | "stopped";
  }[];
  repair?: string;
  testStates?: readonly CheckState[];
  kind: ThingKind;
  title: string;
  line: string;
  /** A person or an agent. */
  who?: string;
  date?: string;
  check?: string;
  key?: string;
  quote?: string;
  files?: readonly ResultFile[];
  state?: "shipped" | "review" | CheckState;
  steps?: readonly [done: number, total: number];
  /** What a wait is about, as its picture. */
  amount?: string;
  days?: readonly string[];
  /** Set when the task is not part of the plan. */
  outside?: boolean;
  links?: readonly string[];
  revision?: number;
  evidence?: string;
  supersededBy?: string;
  usedBy?: string;
}

export interface ResultFile {
  name: string;
  kind?: "Document" | "Email" | "Spreadsheet";
  preview: FileThumbnailPreview;
}

export interface ChapterEvent {
  name: string;
  line: string;
  who: string;
  date: string;
  kind:
    | "round"
    | "plan"
    | "update"
    | "read-back"
    | "pursuit"
    | "check"
    | "terms"
    | "stop"
    | "reopen";
  key: string;
  revision: number;
  links?: readonly string[];
}

export interface Chapter {
  id: string;
  href?: string;
  name: string;
  dates: string;
  notesList?: readonly string[];
  things: readonly Thing[];
  tasksDone: number;
  notes: number;
  plan?: string;
  tasksFailed?: number;
  tasksOpen?: number;
  ended?: string;
  live?: boolean;
  /** Who sent the update that closed it. */
  by?: string;
  events?: readonly ChapterEvent[];
  spend?: string;
}

export interface Step {
  id: string;
  title: string;
  line: string;
  check?: string;
  key?: string;
  /** The person it will need. */
  needs?: string;
  proposed?: boolean;
  symbol?: "page" | "document" | "plan";
  links?: readonly string[];
  revision?: number;
  repairOf?: string;
  repairDescription?: string;
  decider?: string;
  verifies?: string;
  blockedBy?: readonly string[];
}

/** A part of the plan at 50 tasks and more. */
export interface Milestone {
  id: string;
  name: string;
  check?: string;
  done: number;
  live: number;
  planned: number;
  failed?: number;
}

export interface PlanRevision {
  number: number;
  reason: string;
  difference: string;
  done: number;
  total: number;
  discovered: number;
  discoveredSince?: number;
  previous?: number;
  canceled?: readonly string[];
  leftOut?: readonly string[];
  progress?: {
    underWay: number;
    planned: number;
    failed: number;
    canceled: number;
  };
  liveExceptions?: readonly string[];
}

export interface PlanTask {
  id: string;
  href?: string;
  title: string;
  milestone?: string;
  state: "done" | "live" | "planned" | "failed" | "canceled";
  key?: string;
  revision?: number;
  who?: string;
  line?: string;
  outside?: boolean;
}

export interface GoalRoad {
  chapters: readonly Chapter[];
  steps: readonly Step[];
  checks: readonly Check[];
  startLabel: string;
  lastSeenChapterId?: string;
  endState?: "achieved" | "dropped";
}

export function liveChapter(
  scene: Pick<GoalRoad, "chapters">,
): Chapter | undefined {
  const last = scene.chapters.at(-1);
  return last?.live ? last : undefined;
}

export function pastChapters(
  scene: Pick<GoalRoad, "chapters">,
): readonly Chapter[] {
  return scene.chapters.filter((chapter) => !chapter.live);
}

export function count(n: number, one: string, many = `${one}s`): string {
  return `${String(n)} ${n === 1 ? one : many}`;
}

export interface Tally {
  kind: "done" | "decided" | "stopped" | "made";
  text: string;
}

/** What came of a chapter, in words. At most two: the calm form. */
export function tallies(
  t: Translate,
  chapter: Chapter,
  max = 2,
): readonly Tally[] {
  const of = (kind: ThingKind) =>
    chapter.things.filter((thing) => thing.kind === kind).length;
  const made = of("made");
  const decided = of("decided");
  const stopped = of("stopped");
  const list: Tally[] = [];
  if (chapter.tasksDone)
    list.push({
      kind: "done",
      text: t("ui.goals.liveRoad.tasksDone", { count: chapter.tasksDone }),
    });
  if (made)
    list.push({
      kind: "made",
      text: t("ui.goals.liveRoad.results", { count: made }),
    });
  if (stopped)
    list.push({
      kind: "stopped",
      text: t("ui.goals.liveRoad.tasksFailed", { count: stopped }),
    });
  if (decided)
    list.push({
      kind: "decided",
      text: t("ui.goals.liveRoad.decisions", { count: decided }),
    });
  return list.slice(0, max);
}

export function chapterSays(t: Translate, chapter: Chapter): string {
  return [
    ...tallies(t, chapter, 4).map(({ text }) => text),
    ...(chapter.tasksOpen
      ? [t("ui.goals.liveRoad.tasksOpen", { count: chapter.tasksOpen })]
      : []),
    ...(chapter.notes
      ? [t("ui.goals.liveRoad.notes", { count: chapter.notes })]
      : []),
  ].join(", ");
}

export function passedChecks(chapter: Chapter): readonly Thing[] {
  const found = chapter.things.filter(({ kind }) => kind === "checked");
  return found.length > 1 && found.every(({ state }) => state === "passed")
    ? found
    : [];
}

export function plannedSteps(scene: GoalRoad) {
  const first = scene.steps.find((step) => !step.proposed && !step.needs);
  const needs = scene.steps.find((step) => step.needs);
  return [
    first,
    needs,
    ...scene.steps.filter((step) => step !== first && step !== needs),
  ].filter((step): step is Step => !!step);
}
