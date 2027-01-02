import type { ReactNode } from "react";
import type { QuestionPick } from "../../tasks/task-page/model";
import type { SceneNavigation } from "../../../../shell/route-navigation";
import type {
  RoadActor,
  RoadMotion,
  StandingRhythm,
} from "@lorebay/ui/goal-live-road";
import type { PeriodGridCheckState } from "@lorebay/ui/period-grid";
import type { RecordPinControls } from "@lorebay/ui/pin-button";
import type { SuggestionReceipt } from "@lorebay/ui/receipt-row";
import type { StepUpDecision } from "../../requests/step-up/model";
import type { StepUpViewProps } from "../../requests/step-up/step-up-view";
import type {
  Ask,
  Chapter,
  Decision,
  GoalDecisionScope,
  GoalHealth,
  Scene,
  ScopedChapter,
} from "./records";
import type { LiveViewAddress, Open } from "./address";

export { useMedia } from "@lorebay/ui/goal-live-road";
export type { Open } from "./address";

export type OpenGoalPanel = (target: Open, origin?: HTMLElement) => void;

export type Answer = Decision & {
  scope: GoalDecisionScope;
  requestId: string;
  actorId?: string;
  actor: string;
  channel: "web" | "chat";
  at?: number;
  alreadyAnswered?: boolean;
  addressed?: string;
  addressedRecordId?: string;
  payment?: { amount?: string; payee?: string };
};

type HeldAnswer = { answer: Answer; seconds: number };

export interface Suggestion {
  goalId: string;
  spaceId: string;
  authorId: string;
  resultPanel?: "plan";
  about: string;
  text: string;
  /** The author's correction retained on this suggestion. */
  reply?: string;
  receipt: Extract<
    SuggestionReceipt,
    { stage: "sent" | "picked-up" | "read-back" | "addressed" | "withdrawn" }
  >;
  revision: number;
  author: string;
  outdated?: boolean;
}

export type StandingGridReading = {
  dueDay?: string;
  checked?: { day: string; actor: string };
  state: PeriodGridCheckState;
  value?: string;
};

export type StandingGridPeriod = {
  id: string;
  number: number;
  state: "held" | "failed" | "missing";
  spend?: { amount: number; over?: boolean };
  checks: Readonly<Partial<Record<string, StandingGridReading>>>;
  runs: Readonly<Partial<Record<string, { runs: number; failed?: number }>>>;
  decisions?: { decided: number; deadEnds?: number; lines?: readonly string[] };
};

export type StandingGrid = {
  unit: "week";
  checks: readonly { id: string; label: string }[];
  /** A periodic kind runs every period, so a period without its runs is an alert. */
  taskKinds: readonly { id: string; label: string; periodic: boolean }[];
  /** Closed periods, oldest first. */
  periods: readonly StandingGridPeriod[];
  current?: {
    id: string;
    number: number;
    since: string;
    headline?: string;
    spend?: number;
    checks: Readonly<Partial<Record<string, StandingGridReading>>>;
    work: readonly {
      kind: string;
      key: string;
      title?: string;
      done: number;
      working: number;
      planned: number;
    }[];
    requests: readonly {
      id: string;
      asker: string;
      text: string;
      age: string;
    }[];
    decisions: readonly { text: string; deadEnd?: string }[];
  };
  summary?: { ageMinutes: number; due: string };
};

export type StandingLive = {
  rhythm: StandingRhythm;
  periodEnd: string;
  earlierPeriods: readonly ScopedChapter[];
  grid?: StandingGrid;
};

export interface GoalLiveViewProps extends SceneNavigation {
  goalId: string;
  goalKey: string;
  duplicateTaskKeys?: ReadonlySet<string>;
  scene: Scene;
  standing?: StandingLive;
  pin?: RecordPinControls;
  spaceBanner?: ReactNode;
  confirmationBar?: (layout: "canvas" | "outline") => ReactNode;
  address: LiveViewAddress;
  onAddressChange: (
    update: (current: LiveViewAddress) => LiveViewAddress,
  ) => void;
  actors: Readonly<Record<string, RoadActor>>;
  phone: boolean;
  shortcuts: boolean;
  onBack?: () => void;
  onRetry?: () => void;
  onNavigate: (href: string) => void;
  onCopyLink: (href: string) => void;
  canDecide: (requestId: string) => boolean;
  canStepUp: (requestId: string) => boolean;
  onStepUpDecision: (decision: StepUpDecision) => void;
  canSuggest: boolean;
  canAssign: boolean;
  stopAuthority?: "direct" | "request";
  onDecision: (ask: Ask, decision: Omit<Decision, "ask">) => void;
  onUndo: (pick: QuestionPick) => void;
  /** Correction intent attaches a reply to the current suggestion. */
  onSuggest: (
    id: string,
    text: string,
    revision: number,
    intent?: "correction",
  ) => void;
  onWithdrawSuggestion: () => void;
  answers?: readonly Answer[];
  heldAnswers?: readonly HeldAnswer[];
  receipt?: Answer & { stage: "answered" | "picked-up" | "addressed" };
  suggestion?: Suggestion;
  catchUp?: {
    lastSeenAt: {
      dateTime: string;
      ageMinutes: number;
      counts: {
        updates: number;
        plan: number;
        results: number;
        checks?: number;
        failed?: number;
        failures?: number;
        answered?: number;
        decisions?: number;
        requests?: number;
        missedWeek?: number;
      };
      allSeen?: boolean;
    };
    latestUpdate?: {
      chapterId: string;
      headline: string;
      author: string;
      statedHealth: GoalHealth;
      healthHref?: string;
    };
    chapterDigests: readonly {
      id: string;
      facts: {
        results: number;
        spend?: string;
      } & (
        | { kind: "standing"; plan: number; missing?: string }
        | {
            kind: "changed";
            checks: number;
            plan: number;
            ended: number;
            failed: number;
            returned: number;
            budgetCrossings: number;
            answered: number;
          }
      );
    }[];
    exceptions: readonly {
      id: string;
      text: string;
      kind: "failedCheck" | "outside" | "failed" | "waiting" | "missed";
      week?: number;
    }[];
    onMarkAllSeen: (() => void) | undefined;
  };
  initialSuggestion?: boolean;
  initialMode?: "canvas" | "outline";
  playback?: RoadMotion;
  focusedDecision?: StepUpViewProps;
}

export type LiveView = Pick<
  GoalLiveViewProps,
  | "scene"
  | "namespace"
  | "navigation"
  | "duplicateTaskKeys"
  | "standing"
  | "phone"
  | "shortcuts"
  | "canDecide"
  | "canStepUp"
  | "onStepUpDecision"
  | "canSuggest"
  | "canAssign"
  | "stopAuthority"
  | "initialSuggestion"
  | "receipt"
  | "suggestion"
> & {
  ask?: Ask;
  webBase: string;
  tasksHref?: string;
  historyHref?: string;
  largeText: boolean;
  live?: Chapter;
  askAt: number;
  askFor: (id: string) => Ask | undefined;
  openRequest?: Ask;
  held?: HeldAnswer;
  heldFor: (id?: string) => HeldAnswer | undefined;
  receiptFor: (id: string) => Answer | undefined;
  confirmation: Scene["confirmation"];
  decide: GoalLiveViewProps["onDecision"];
  undo: GoalLiveViewProps["onUndo"];
  send: GoalLiveViewProps["onSuggest"];
  withdraw: GoalLiveViewProps["onWithdrawSuggestion"];
  navigate: GoalLiveViewProps["onNavigate"];
  task?: string;
  turnAsk: (by: number, excluded?: string) => void;
};

export type PanelSelection = (target: Open) => void;
