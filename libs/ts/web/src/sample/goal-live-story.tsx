"use client";

import {
  paymentDetails,
  receiptChannel,
  receiptText,
  receiptTime,
} from "../views/spaces/outlines/goal-live-view/receipt-text";
import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import { FrameWebBase } from "../shell/app-frame";
import {
  followSampleLink,
  intersectSampleRouteScope,
  SampleRouteScope,
  sampleNavigationAddress,
  sampleRouteAddress,
  sampleStoryWebBase,
} from "./sample-destination";

import { world } from "@lorebay/ui/story-data";
import { sampleNavigation } from "./frame";
import {
  matchedQuestion,
  questionBinding,
  questionBindingKey,
} from "../views/spaces/tasks/task-page/model";
import type { GoalConfirmation } from "../api/goal-confirmation";

import { sampleCounts } from "./frame";
import { routePath } from "../routes";

import {
  colleaguePin,
  storyPinReader,
  useStoryRecordPin,
  withStoryPins,
} from "./story-pin-controls";
import { goalLivePin } from "./story-pin-records";
import { SpaceStoryLinks, useSpaceStoryReader } from "./space-story-route";
import {
  GoalLiveView,
  type LiveViewAddress,
} from "../views/spaces/outlines/goal-live-view/goal-live-view";
import type {
  Answer,
  Suggestion,
} from "../views/spaces/outlines/goal-live-view/view-model";
import type {
  Ask,
  ConfirmationEvidence,
  Decision,
  Scene,
} from "../views/spaces/outlines/goal-live-view/records";
import type {
  StepUpDecision,
  StepUpRequest,
  StepUpState,
} from "../views/spaces/requests/step-up/model";
import { SampleAppFrame } from "./frame-search";
import type { StoryOutcome } from "./story-session";
import type { Request } from "../views/spaces/requests/request";
import { useMedia, type RoadMotion } from "@lorebay/ui/goal-live-road";
import {
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
  useSyncExternalStore,
  type Dispatch,
  type MouseEvent,
  type ReactNode,
  type SetStateAction,
} from "react";
import { sharedFrame } from "./frame";
import {
  goalLiveActors,
  goalLiveAsksWithChat,
  goalDecisionRecordId,
  goalLiveSample,
  settle,
} from "./goal-live";
import { goalCatchUp } from "./goal-catch-up";
import { quotedWords } from "./goal-words";
import { GoalStory } from "./goal-story";
import { stepUpLinks } from "./people-step-up";
import { useRoutedSpaceFrame } from "./space-story-route";
import type { RequestChatConnection } from "./request-chat";

const holdTime = 10_000;
const pickedUpTime = 1_800;
const addressedTime = 4_000;

type GoalDecision = Omit<Decision, "ask"> & { passes?: readonly string[] };
type StoredAnswer = GoalDecision & {
  ask: string;
  scope: Answer["scope"];
  requestId: string;
  actorId?: string;
  actor: string;
  channel: Answer["channel"];
  at?: number;
  alreadyAnswered?: boolean;
  addressed?: string;
  addressedRecordId?: string;
  payment?: Answer["payment"];
};
type Held = { answer: StoredAnswer; until: number };
interface Answers {
  answered: readonly StoredAnswer[];
  held: readonly Held[];
}

interface LinkedDecisions {
  reader: string;
  readerId: string;
  role: Scene["role"];
  pursuingAgentId: string | undefined;
  connectionsFor: (request: Request) => readonly RequestChatConnection[];
  recipientFor: (request: Request) => { name: string; id: string } | undefined;
  canDecide: (request: Request) => boolean;
  read: (
    request: Request,
  ) => { outcome: StoryOutcome; until?: number } | undefined;
  decide: (request: Request, decision?: GoalDecision) => void;
  navigate: (href: string) => void;
}

const empty: Answers = { answered: [], held: [] };

function questionFor(scene: Scene, ask: Ask) {
  return questionBinding(
    scene.decisionScope.organizationId,
    scene.decisionScope.spaceId,
    scene.decisionScope.goalId,
    {
      id: ask.request.recordId ?? ask.request.id,
      version: ask.request.submittedVersion ?? 1,
      wording: ask.request.question,
      options: ask.request.options,
    },
  );
}

function receiptRecord(scene: Scene, ask: Ask) {
  const scope = {
    scope: scene.decisionScope,
    requestId: ask.request.recordId ?? ask.request.id,
  };
  const record =
    ask.id === "payment"
      ? ["d-paid", "Print order decision"]
      : ask.id === "result"
        ? ["d-review", "Crew FAQ and emails review"]
        : ask.id === "question"
          ? ["d-send", "Launch email send-date decision"]
          : ask.id === "confirm"
            ? undefined
            : [goalDecisionRecordId(ask.id), ask.title];
  if (!record) return scope;
  return { ...scope, addressed: record[1], addressedRecordId: record[0] };
}

let answersDatabase: Promise<IDBDatabase> | undefined;

function answerStore() {
  answersDatabase ??= new Promise((resolve, reject) => {
    const request = indexedDB.open("lorebay-goal-live-stories", 1);
    request.onupgradeneeded = () => {
      request.result.createObjectStore("answers");
    };
    request.onsuccess = () => {
      resolve(request.result);
    };
    request.onerror = () => {
      reject(request.error ?? new Error("Answer storage failed"));
    };
  });
  return answersDatabase;
}

function answerKey(story: string) {
  const idKey = "lorebay-goal-live-story-tab";
  const known = sessionStorage.getItem(idKey);
  if (known) return `${known}:${story}`;
  const id = crypto.randomUUID();
  sessionStorage.setItem(idKey, id);
  return `${id}:${story}`;
}

async function readAnswers(key: string): Promise<Answers | undefined> {
  const database = await answerStore();
  return new Promise((resolve, reject) => {
    const request = database
      .transaction("answers")
      .objectStore("answers")
      .get(key);
    request.onsuccess = () => {
      resolve(request.result as Answers | undefined);
    };
    request.onerror = () => {
      reject(request.error ?? new Error("Answer storage failed"));
    };
  });
}

function answerIdentity(answer: StoredAnswer) {
  return answer.question
    ? questionBindingKey(answer.question)
    : [
        answer.scope.organizationId,
        answer.scope.spaceId,
        answer.scope.goalId,
        answer.requestId,
      ].join(":");
}

function reviseAnswers(current: Answers, now: number): Answers {
  const expired = current.held.filter(({ until }) => until <= now);
  if (!expired.length) return current;
  return {
    held: current.held.filter(({ until }) => until > now),
    answered: [
      ...current.answered,
      ...expired
        .filter(
          ({ answer }) =>
            !current.answered.some(
              (settled) => answerIdentity(settled) === answerIdentity(answer),
            ),
        )
        .sort((a, b) => a.until - b.until)
        .map(({ answer, until }) => ({ ...answer, at: until })),
    ],
  };
}

async function writeAnswers(key: string, answers: Answers) {
  const database = await answerStore();
  await new Promise<void>((resolve, reject) => {
    const transaction = database.transaction("answers", "readwrite");
    transaction.objectStore("answers").put(answers, key);
    transaction.oncomplete = () => {
      resolve();
    };
    transaction.onerror = () => {
      reject(transaction.error ?? new Error("Saving the answer failed"));
    };
    transaction.onabort = () => {
      reject(transaction.error ?? new Error("Saving the answer failed"));
    };
  });
}

function mergeAnswers(
  current: Answers,
  incoming: readonly StoredAnswer[],
): Answers {
  const answered = new Map(
    current.answered.map((answer) => [answerIdentity(answer), answer]),
  );
  for (const answer of incoming) {
    const id = answerIdentity(answer);
    const prior = answered.get(id);
    if (!prior || (answer.at ?? Infinity) < (prior.at ?? Infinity))
      answered.set(id, answer);
  }
  return {
    answered: [...answered.values()].sort(
      (first, second) => (first.at ?? 0) - (second.at ?? 0),
    ),
    held: current.held.filter(
      ({ answer }) => !answered.has(answerIdentity(answer)),
    ),
  };
}

function namedAnswer(start: ReturnType<typeof goalLiveSample>): Answers {
  const demo = start.heldPick ?? start.answerRace;
  const ask = start.asks.find(({ id }) => id === demo?.ask);
  if (!ask) return empty;
  const now = Date.now();
  const local = Boolean(start.heldPick);
  const label = start.heldPick?.label ?? "Dec 15";
  const answer: StoredAnswer = {
    ask: ask.id,
    verb: "Answered",
    answer: label,
    alreadyAnswered: Boolean(start.answerRace),
    actor: start.reader,
    actorId: start.readerId,
    channel: local ? "web" : "chat",
    picked: local,
    question: questionFor(start, ask),
    optionId: ask.request.options?.find(({ label: name }) => name === label)
      ?.id,
    at: local ? now : Date.UTC(2026, 10, 25, 10, 24),
    ...receiptRecord(start, ask),
  };
  return local
    ? { held: [{ answer, until: now + holdTime }], answered: [] }
    : { held: [], answered: [answer] };
}

type AnswerSnapshot = { answers: Answers; changedAt: number };
const emptySnapshot: AnswerSnapshot = { answers: empty, changedAt: 0 };
const noLocalAnswers = {
  subscribe: () => () => undefined,
  read: () => emptySnapshot,
  update: () => undefined,
};

function openAnswerOwner(key: string, storageKey: string, initial: Answers) {
  let snapshot: AnswerSnapshot = { answers: initial, changedAt: Date.now() };
  const listeners = new Set<() => void>();
  let channel: BroadcastChannel | undefined;
  let timer: number | undefined;
  let loaded = false;
  let writes = Promise.resolve();

  function connect() {
    if (channel) return channel;
    channel = new BroadcastChannel(key);
    channel.onmessage = ({ data }: MessageEvent<readonly StoredAnswer[]>) => {
      commit(mergeAnswers(snapshot.answers, data));
    };
    return channel;
  }

  function schedule() {
    window.clearTimeout(timer);
    const deadline = Math.min(
      ...snapshot.answers.held.map(({ until }) => until),
    );
    if (Number.isFinite(deadline)) {
      timer = window.setTimeout(
        () => {
          const before = snapshot.answers;
          const revised = reviseAnswers(before, Date.now());
          if (revised === before) schedule();
          else commit(revised, before);
        },
        Math.max(0, deadline - Date.now()),
      );
    } else if (listeners.size === 0) {
      channel?.close();
      channel = undefined;
    }
  }

  function commit(answers: Answers, publishSince?: Answers) {
    if (answers === snapshot.answers) return;
    snapshot = { answers, changedAt: Date.now() };
    writes = writes
      .then(() => writeAnswers(storageKey, answers))
      .catch(() => undefined);
    if (publishSince) {
      const prior = new Set(publishSince.answered.map(answerIdentity));
      const settled = answers.answered.filter(
        (answer) => !prior.has(answerIdentity(answer)),
      );
      if (settled.length) connect().postMessage(settled);
    }
    schedule();
    for (const listener of listeners) listener();
  }

  return {
    subscribe: (listener: () => void) => {
      listeners.add(listener);
      connect();
      if (!loaded) {
        loaded = true;
        const initial = snapshot;
        void readAnswers(storageKey).then(
          (stored) => {
            if (snapshot === initial && stored)
              commit(reviseAnswers(stored, Date.now()), stored);
          },
          () => undefined,
        );
        schedule();
      }
      return () => {
        listeners.delete(listener);
        if (!snapshot.answers.held.length && listeners.size === 0) {
          channel?.close();
          channel = undefined;
        }
      };
    },
    read: () => snapshot,
    update: (change: (current: Answers, now: number) => Answers) => {
      const now = Date.now();
      const before = snapshot.answers;
      commit(change(reviseAnswers(before, now), now), before);
    },
  };
}

const answerOwners = new Map<string, ReturnType<typeof openAnswerOwner>>();

function localAnswerOwner(key: string, start: Scene) {
  const storageKey = answerKey(key);
  const known = answerOwners.get(storageKey);
  if (known) return known;
  const owner = openAnswerOwner(key, storageKey, namedAnswer(start));
  answerOwners.set(storageKey, owner);
  return owner;
}

function useAnswers(start: Scene, state: string, share = false) {
  const demo =
    state === "held-pick" || state === "answer-race" ? ":" + state : "";
  const scope = start.decisionScope;
  const key = [
    "lorebay:story:goal-live:v3",
    scope.organizationId,
    scope.spaceId,
    scope.goalId,
    start.readerId,
    state + demo,
  ].join(":");
  const owner = useMemo(
    () => (share ? noLocalAnswers : localAnswerOwner(key, start)),
    [key, share, start],
  );
  const { answers: stored, changedAt } = useSyncExternalStore(
    owner.subscribe,
    owner.read,
    noLocalAnswers.read,
  );
  const [tick, setTick] = useState(Date.now);
  const clock = Math.max(tick, changedAt);
  const answers = useMemo(() => {
    const asks = [
      ...start.asks,
      ...(start.otherAsks ?? []),
      start.confirmation?.request,
    ];
    const visible = (answer: StoredAnswer) =>
      answer.scope.goalId === start.decisionScope.goalId &&
      answer.scope.spaceId === start.decisionScope.spaceId &&
      answer.scope.organizationId === start.decisionScope.organizationId &&
      asks.some(
        (ask) =>
          ask &&
          (ask.request.recordId ?? ask.request.id) === answer.requestId &&
          (!answer.question ||
            matchedQuestion(
              questionFor(start, ask),
              answer.question,
              answer.optionId,
            )),
      );

    return {
      answered: stored.answered.filter(visible),
      held: stored.held.filter(
        ({ answer }) => visible(answer) && answer.actorId === start.readerId,
      ),
    };
  }, [start, stored]);

  const at = answers.answered.at(-1)?.at;
  const nextReceipt =
    at !== undefined && clock < at + pickedUpTime
      ? at + pickedUpTime
      : at !== undefined && clock < at + addressedTime
        ? at + addressedTime
        : Infinity;
  const next = Math.min(
    nextReceipt,
    ...answers.held.map(({ until }) => Math.min(until, clock + 1_000)),
  );
  useEffect(() => {
    if (!Number.isFinite(next)) return;
    const timer = window.setTimeout(
      () => {
        setTick(Date.now());
      },
      Math.max(1, next - Date.now()),
    );
    return () => {
      window.clearTimeout(timer);
    };
  }, [next]);

  return { answers, clock, update: owner.update };
}

const pendingForms: Readonly<Record<string, LiveViewAddress["open"]>> = {
  task: { kind: "task", id: "t-43" },
  selected: { kind: "record", id: "f-limits" },
  payment: { kind: "request", id: "payment" },
  "payment-gate": { kind: "request", id: "payment" },
  result: { kind: "request", id: "result" },
  question: { kind: "request", id: "question" },
  "held-pick": { kind: "request", id: "question" },
  "answer-race": { kind: "request", id: "question" },
  "claimed-done": { kind: "request", id: "confirm" },
  "confirm-focused": { kind: "request", id: "confirm" },
  "claimed-focused": { kind: "request", id: "confirm" },
  "done-viewer": { kind: "request", id: "confirm" },
  blocked: { kind: "request", id: "blocked" },
  suggest: { kind: "step", id: "s-recheck" },
  sent: { kind: "step", id: "s-recheck" },
  "picked-up": { kind: "step", id: "s-recheck" },
  understood: { kind: "step", id: "s-recheck" },
  addressed: { kind: "step", id: "s-recheck" },
  "addressed-without-read-back": { kind: "step", id: "s-recheck" },
  "addressed-with-decision": { kind: "step", id: "s-recheck" },
  withdrawn: { kind: "step", id: "s-recheck" },
  corrected: { kind: "step", id: "s-recheck" },
  outdated: { kind: "step", id: "s-recheck" },
  revised: { kind: "plan" },
  plan: { kind: "plan" },
  "out-of-plan": { kind: "plan" },
  proposed: { kind: "plan" },
  history: { kind: "history" },
  "standing-history": { kind: "history" },
  "waiting-other": { kind: "work" },
};

const sentAt = { label: "Nov 25, 10:00 AM", dateTime: "2026-11-25T10:00:00" };
const pickedUpAt = { label: "10:02 AM", dateTime: "2026-11-25T10:02:00" };
const readBackAt = { label: "10:03 AM", dateTime: "2026-11-25T10:03:00" };
const addressedAt = { label: "10:08 AM", dateTime: "2026-11-25T10:08:00" };
const verifiedReadBack = {
  text: "Understood as “I’ll verify the live Plans page against our signed sheet before the send.”",
  time: readBackAt,
};

function suggestionFor(scene: Scene, state: string): Suggestion | undefined {
  let receipt: Suggestion["receipt"];
  switch (state) {
    case "sent":
      receipt = { stage: "sent", sent: sentAt };
      break;
    case "picked-up":
      receipt = { stage: "picked-up", sent: sentAt, pickedUp: pickedUpAt };
      break;
    case "understood":
    case "corrected":
    case "outdated":
      receipt = {
        stage: "read-back",
        sent: sentAt,
        pickedUp: pickedUpAt,
        readBack: verifiedReadBack,
      };
      break;
    case "withdrawn":
      receipt = { stage: "withdrawn", sent: sentAt, time: pickedUpAt };
      break;
    case "addressed":
    case "addressed-without-read-back":
      receipt = {
        stage: "addressed",
        sent: sentAt,
        pickedUp: pickedUpAt,
        readBack: state === "addressed" ? verifiedReadBack : undefined,
        time: addressedAt,
        result: {
          label: "Plan changed: +2 planned tasks",
          href: scene.liveHref,
        },
        note:
          state === "addressed-without-read-back"
            ? "Use the signed plan sheet for both pages."
            : undefined,
      };
      break;
    case "addressed-with-decision": {
      const decision = scene.chapters[0]?.things.find(
        ({ id }) => id === "d-sheet",
      );
      if (!decision) return;
      receipt = {
        stage: "addressed",
        sent: sentAt,
        pickedUp: pickedUpAt,
        readBack: verifiedReadBack,
        time: addressedAt,
        result: {
          label: decision.title,
          href: `${scene.goalHref}/live?at=1#${decision.id}`,
        },
      };
      break;
    }
    default:
      return;
  }
  return {
    goalId: scene.id,
    spaceId: scene.spaceId,
    authorId: scene.readerId,
    about: "s-recheck",
    text: "Compare the public Plans page with the signed plan sheet before sending.",
    author: scene.reader,
    receipt,
    revision:
      state === "outdated"
        ? 2
        : (scene.steps.find(({ id }) => id === "s-recheck")?.revision ??
          scene.plan?.number ??
          1),
    outdated: state === "outdated",
    resultPanel:
      state === "addressed" || state === "addressed-without-read-back"
        ? "plan"
        : undefined,
  };
}

function confirmationPreview(
  evidence: ConfirmationEvidence,
  revision: number,
): GoalConfirmation {
  return {
    revision,
    effects: [evidence.effect],
    spend: [evidence.spend],
    checks: evidence.checks.map(
      ({ key, text, by, when, proof, href, claim, needsOwnerPass }) => {
        const row = {
          key,
          wording: quotedWords(text, world.me.name),
          state_line: `${by} · ${when}`,
          source: by,
        };
        const entry = { label: proof, url: href ?? null, attached: null };
        return (needsOwnerPass ?? Boolean(claim))
          ? { ...row, state: "claimed_pass", evidence: [entry] }
          : {
              ...row,
              state: "passed",
              evidence: [entry],
              corroboration: claim,
            };
      },
    ),
  };
}

function stepUpRequest(scene: Scene): StepUpRequest | undefined {
  const evidence = scene.confirmation;
  const request = evidence?.request;
  if (
    !evidence ||
    !request?.request.recordId ||
    evidence.revision === undefined
  )
    return;
  const actor = goalLiveActors[scene.agent];
  const revision = evidence.revision;
  return {
    id: request.request.id,
    goalBinding: {
      spaceId: scene.decisionScope.spaceId,
      goalId: scene.decisionScope.goalId,
      requestId: request.request.recordId,
    },
    namespace: world.org.slug,
    target: { ...request.request.target, objectId: scene.id },
    asker: {
      kind: "agent",
      name: scene.agent,
      harness: actor?.harness,
      tone: actor?.tint
        ? ({ 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const)[actor.tint]
        : undefined,
      sponsor: scene.sponsor,
    },
    age: scene.round?.age ?? request.age,
    subject: {
      kind: "goal",
      title: "Confirm achievement",
      confirm: "Confirm achieved",
      consequence: evidence.effect,
      revision,
      preview: evidence.preview ?? confirmationPreview(evidence, revision),
    },
  };
}

function StoryAddress({
  openAddress,
  children,
}: {
  openAddress: () => LiveViewAddress;
  children: (
    address: LiveViewAddress,
    setAddress: Dispatch<SetStateAction<LiveViewAddress>>,
  ) => ReactNode;
}) {
  const [address, setAddress] = useState(openAddress);
  return children(address, setAddress);
}

function GoalOutlineStory({
  state,
  phone: requestedPhone = false,

  addressedChapter,
  addressedScene,
  addressedRecord,
  addressedRequest,
  focusedRequestId,
  readOnly = false,
  linked,
}: {
  state: string;
  phone?: boolean;

  addressedChapter?: string;
  addressedScene?: ReturnType<typeof goalLiveSample>;
  addressedRecord?: string;
  addressedRequest?: string;
  focusedRequestId?: string;
  readOnly?: boolean;
  linked?: LinkedDecisions;
}) {
  const webBase = sampleStoryWebBase(useContext(FrameWebBase));
  const narrow = useMedia("(max-width: 640px)");
  const phone = requestedPhone || narrow;
  const [online, setOnline] = useState(false);
  const [back, setBack] = useState(false);
  const start = useMemo(() => {
    const sample =
      addressedScene ??
      goalLiveSample(readOnly ? "read-only" : online ? "after" : state);
    const evidence = sample.confirmation;
    const revision = evidence?.revision;
    const existing = evidence?.request;
    const active =
      sample.asks.find(({ id }) => id === existing?.id) ?? existing;
    const bound =
      !addressedScene && evidence && active && revision !== undefined
        ? {
            ...active,
            request: {
              ...active.request,
              submittedVersion: revision,
              stepUpHref: evidence.href,
            },
          }
        : undefined;
    const scene =
      bound && evidence && revision !== undefined
        ? {
            ...sample,
            asks: sample.asks.map((ask) => (ask.id === bound.id ? bound : ask)),
            confirmation: {
              ...evidence,
              request: bound,
              preview:
                evidence.preview ?? confirmationPreview(evidence, revision),
            },
          }
        : sample;
    if (!linked) return scene;
    return {
      ...scene,
      reader: linked.reader,
      readerId: linked.readerId,
      role: linked.role,
      asks: goalLiveAsksWithChat(
        scene.asks,
        linked.readerId,
        linked.pursuingAgentId ?? scene.agentId,
        linked.connectionsFor,
        linked.recipientFor,
      ),
      otherAsks:
        scene.otherAsks &&
        goalLiveAsksWithChat(
          scene.otherAsks,
          linked.readerId,
          linked.pursuingAgentId ?? scene.agentId,
          linked.connectionsFor,
          linked.recipientFor,
        ),
    };
  }, [online, state, readOnly, linked, addressedScene]);
  const local = useAnswers(start, state, !!linked);
  const [linkedClock, setLinkedClock] = useState(Date.now);
  const answers = linked
    ? [
        ...new Map(
          [
            ...start.asks,
            ...(start.otherAsks ?? []),
            ...(start.confirmation?.request
              ? [start.confirmation.request]
              : []),
          ].map((ask) => [ask.request.id, ask]),
        ).values(),
      ].reduce<Answers>((current, ask) => {
        const saved = linked.read(ask.request);
        if (!saved) return current;
        const { outcome, until } = saved;
        const question =
          ask.request.kind === "Question" &&
          outcome.requestVersion === (ask.request.submittedVersion ?? 1)
            ? questionFor(start, ask)
            : undefined;
        if (
          ask.request.kind === "Question" &&
          outcome.verb === "Answered" &&
          (!question ||
            (outcome.optionId &&
              !ask.request.options?.some(
                ({ id, label }) =>
                  id === outcome.optionId && label === outcome.answer,
              )))
        )
          return current;
        const answer: StoredAnswer = {
          ask: ask.id,
          verb: outcome.verb,
          answer: outcome.answer,
          reason:
            outcome.reason ??
            (outcome.verb === "Not yet" ? outcome.answer : undefined),
          actor: outcome.actor ?? linked.reader,
          actorId: outcome.actorId,
          optionId: outcome.optionId,
          question,
          payment:
            outcome.verb === "Approved"
              ? paymentDetails(ask.request)
              : undefined,
          channel:
            outcome.channel === "in chat"
              ? ("chat" as const)
              : ("web" as const),
          at: outcome.at,
          alreadyAnswered:
            outcome.replacedPick && outcome.channel === "in chat",
          picked: outcome.optionId !== undefined,
          operation: outcome.operation,
          details: outcome.confirmation
            ? { ...outcome.details, version: outcome.confirmation.revision }
            : outcome.details,
          passes: outcome.confirmation?.passes,
          ...receiptRecord(start, ask),
        };
        return until === undefined
          ? { ...current, answered: [...current.answered, answer] }
          : { ...current, held: [...current.held, { answer, until }] };
      }, empty)
    : local.answers;
  const last = answers.answered.reduce<StoredAnswer | undefined>(
    (latest, answer) =>
      !latest || (answer.at ?? -Infinity) >= (latest.at ?? -Infinity)
        ? answer
        : latest,
    undefined,
  );
  const clock = linked
    ? Math.max(
        linkedClock,
        last?.at ?? 0,
        ...answers.held.map(({ answer }) => answer.at ?? 0),
      )
    : local.clock;
  const linkedNeedsClock =
    linked &&
    (answers.held.length > 0 ||
      (!last?.alreadyAnswered &&
        last?.at !== undefined &&
        clock < last.at + addressedTime));
  useEffect(() => {
    if (!linkedNeedsClock) return;
    const timer = window.setInterval(() => {
      setLinkedClock(Date.now());
    }, 250);
    return () => {
      window.clearInterval(timer);
    };
  }, [linkedNeedsClock]);
  const [location, setLocation] = useState<string>();
  const [shortcuts, setShortcuts] = useState(true);
  const standing = start.standing;
  const missingUpdate =
    state === "standing-catch-up-missing"
      ? start.standingCatchUp?.exceptions[0]
      : undefined;
  const openAddress = (): LiveViewAddress => ({
    zoom:
      state === "overview"
        ? 0
        : ["detail", "older", "history-at-scale"].includes(state)
          ? 2
          : 1,
    chapterId:
      addressedChapter ??
      (state === "older" ? start.chapters[1]?.id : undefined),
    open:
      !back && addressedRequest
        ? { kind: "request", id: addressedRequest }
        : !back && addressedRecord
          ? { kind: "record", id: addressedRecord }
          : !back && addressedChapter && requestedPhone
            ? { kind: "chapter", id: addressedChapter }
            : !back && state === "older" && requestedPhone && start.chapters[1]
              ? { kind: "chapter", id: start.chapters[1].id }
              : back
                ? undefined
                : missingUpdate
                  ? { kind: "chapter", id: missingUpdate.id }
                  : pendingForms[state],
    version: state === "kept-version" ? 1 : undefined,
    ...(state.startsWith("standing-grid") ? { view: "grid" } : {}),
  });
  const [suggestion, setSuggestion] = useState(() =>
    suggestionFor(start, state),
  );
  const [sentInteractively, setSentInteractively] = useState(false);
  const catchUpScope = [
    state,
    start.decisionScope.organizationId,
    start.decisionScope.spaceId,
    start.decisionScope.goalId,
    start.readerId,
    start.role,
  ].join(":");
  const [seenVisit, setSeenVisit] = useState<{ scope: string; scene: Scene }>();
  const seenScene =
    seenVisit?.scope === catchUpScope ? seenVisit.scene : undefined;
  const catchUpSeenChapterId = (
    seenScene ??
    (state === "catch-up-no-update" || state === "catch-up-all-seen"
      ? start
      : undefined)
  )?.chapters.at(-1)?.id;
  const [playback, setPlayback] = useState<RoadMotion | undefined>(() =>
    state === "achievement-motion" || state.startsWith("catch-up")
      ? undefined
      : { event: "catch-up", occurrence: 0 },
  );
  const scene = useMemo(
    () =>
      answers.answered.reduce<Scene>(
        (scene, answer) =>
          answer.verb === "Withdrawn"
            ? {
                ...scene,
                asks: scene.asks.filter(({ id }) => id !== answer.ask),
              }
            : settle(scene, {
                ...answer,
                pendingRace:
                  answer.ask === start.answerRace?.ask &&
                  answer.channel === "chat",
              }),
        start,
      ),
    [answers.answered, start],
  );
  const visibleScene = useMemo(
    () => ({
      ...scene,
      lastSeenChapterId: catchUpSeenChapterId ?? scene.lastSeenChapterId,

      asks: scene.asks,
      otherAsks: [
        ...(scene.otherAsks ?? []),
        ...start.asks.filter(
          ({ id }) => !scene.asks.some((ask) => ask.id === id),
        ),
      ],
    }),
    [catchUpSeenChapterId, scene, start],
  );
  const markCatchUpSeen = useCallback(() => {
    setSeenVisit({ scope: catchUpScope, scene });
  }, [catchUpScope, scene]);
  const receipt = last
    ? {
        ...last,
        stage:
          !last.alreadyAnswered &&
          last.at !== undefined &&
          clock < last.at + pickedUpTime
            ? ("answered" as const)
            : !last.alreadyAnswered &&
                last.at !== undefined &&
                clock < last.at + addressedTime
              ? ("picked-up" as const)
              : ("addressed" as const),
      }
    : undefined;

  useEffect(() => {
    const receipt = suggestion?.receipt;
    if (
      !sentInteractively ||
      (receipt?.stage !== "sent" && receipt?.stage !== "picked-up")
    )
      return;
    const timer = window.setTimeout(
      () => {
        setSuggestion((current) => {
          if (!current || current.receipt !== receipt) return current;
          return {
            ...current,
            receipt:
              receipt.stage === "sent"
                ? {
                    stage: "picked-up",
                    sent: receipt.sent,
                    pickedUp: pickedUpAt,
                  }
                : {
                    ...receipt,
                    stage: "read-back",
                    readBack: {
                      ...verifiedReadBack,
                      text: "Understood as “I’ll review your note against the current plan before the next revision.”",
                    },
                  },
          };
        });
      },
      receipt.stage === "sent" ? 1800 : 2200,
    );
    return () => {
      window.clearTimeout(timer);
    };
  }, [sentInteractively, suggestion]);

  function decide(ask: Ask, decision: GoalDecision) {
    if (linked) {
      linked.decide(ask.request, decision);
      return;
    }
    local.update((current, now) => {
      const answer = {
        ...decision,
        ask: ask.id,
        actor: scene.reader,
        actorId: scene.readerId,
        channel: "web" as const,
        payment:
          decision.verb === "Approved"
            ? paymentDetails(ask.request)
            : undefined,
        at: now,
        ...receiptRecord(scene, ask),
      };
      const identity = answerIdentity(answer);
      if (
        current.answered.some(
          (settled) => answerIdentity(settled) === identity,
        ) ||
        current.held.some(({ answer }) => answerIdentity(answer) === identity)
      )
        return current;
      return decision.picked
        ? {
            ...current,
            held: [...current.held, { answer, until: now + holdTime }],
          }
        : { ...current, answered: [...current.answered, answer] };
    });
    if (decision.verb === "Confirmed") {
      setPlayback((current) => ({
        event: "achieved",
        occurrence: Number(current?.occurrence ?? 0) + 1,
      }));
    }
  }

  const routedFrame = useRoutedSpaceFrame();
  const baseFrame = sharedFrame;
  const routeScope = useContext(SampleRouteScope);
  const frame = {
    ...baseFrame,
    ...routedFrame,
    ...intersectSampleRouteScope(routeScope, routedFrame),
  };
  const routedSpaceHref = addressedScene?.spaceHref;
  const spaceId = routedSpaceHref
    ? routedSpaceHref.split("/")[2]
    : standing
      ? "ops"
      : "crew";
  const space =
    frame.spaces.find(({ href }) => href === routedSpaceHref) ??
    frame.spaces.find(({ id }) => id === spaceId) ??
    baseFrame.spaces.find(({ id, href }) =>
      routedSpaceHref ? href === routedSpaceHref : id === spaceId,
    );
  if (!space) throw new Error("Missing goal space");
  const focused =
    !back && (state === "confirm-focused" || state === "claimed-focused")
      ? stepUpRequest(start)
      : undefined;
  const neutral = scene.surface === "missing" || scene.surface === "offline";
  const canDecide = (id: string) => {
    const candidate = [
      ...scene.asks,
      ...(scene.otherAsks ?? []),
      ...(scene.confirmation?.request ? [scene.confirmation.request] : []),
    ].find((ask) => ask.id === id);
    if (linked) return !!candidate && linked.canDecide(candidate.request);
    return (
      !!candidate &&
      !scene.surface &&
      !scene.ended &&
      scene.role !== "viewer" &&
      (candidate.request.goalAction === "confirm"
        ? scene.role === "owner"
        : !candidate.waitsOn || candidate.waitsOnId === scene.readerId)
    );
  };
  const onBack = () => {
    setBack(true);
    setLocation(focused ? scene.goalHref : frame.namespace.href);
  };
  const t = useTranslations();
  const formats = useFormats();
  const focusedAsk = scene.confirmation?.request;
  const focusedState: StepUpState | undefined =
    focused &&
    (receipt
      ? {
          state: "decided",
          request: focused,
          receipt: {
            title: receiptText(t, formats, receipt),
            actor: {
              name: scene.reader,
              initials: goalLiveActors[scene.reader]?.initials ?? "",
            },
            channel: receiptChannel(t, receipt),
            time: receiptTime(formats, receipt),
          },
        }
      : { state: "pending", request: focused });
  function stepUpDecide(decision: StepUpDecision) {
    const ask = [
      scene.confirmation?.request,
      ...scene.asks,
      ...(scene.otherAsks ?? []),
    ].find(
      (item) =>
        item?.request.recordId === decision.goalBinding?.requestId &&
        item?.request.id === decision.requestId,
    );
    if (
      !decision.goalBinding ||
      decision.goalBinding.goalId !== scene.decisionScope.goalId ||
      decision.goalBinding.spaceId !== scene.decisionScope.spaceId ||
      scene.offlineWithData ||
      !ask ||
      !canDecide(ask.id) ||
      (decision.action !== "confirm" && decision.action !== "declined")
    )
      return;
    const evidence: ConfirmationEvidence | undefined =
      scene.confirmation?.request?.request.recordId === ask.request.recordId
        ? scene.confirmation
        : ask.request.achievement;
    if (
      evidence?.revision === undefined ||
      decision.version !== evidence.revision
    )
      return;
    if (decision.action === "confirm") {
      const required = evidence.checks
        .filter((check) => check.needsOwnerPass ?? Boolean(check.claim))
        .map(({ key }) => key);
      const reported = new Set(decision.passes);
      if (
        required.length !== reported.size ||
        !required.every((id) => reported.has(id))
      )
        return;
    }
    decide(ask, {
      verb: decision.action === "confirm" ? "Confirmed" : "Not yet",
      operation:
        decision.action === "confirm" ? "confirm_goal" : "not_yet_goal",
      answer: decision.reason ?? "Achieved",
      reason: decision.reason,
      details: {
        version:
          typeof decision.version === "number" ? decision.version : undefined,
      },
      passes: decision.passes,
    });
  }

  function navigateLocation(
    href: string,
    setAddress?: Dispatch<SetStateAction<LiveViewAddress>>,
  ) {
    const target = sampleNavigationAddress(webBase, href, frame);
    if (!target) return;
    setLocation(target.href);
    const url = new URL(target.href, webBase);
    const id = decodeURIComponent(url.hash.slice(1));
    if (setAddress && target.id === "goal_live") {
      const record = scene.chapters
        .flatMap(({ things }) => things)
        .find((thing) => thing.id === id || thing.aliases?.includes(id));
      if (record)
        setAddress((current) => ({
          ...current,
          open: { kind: "record", id: record.id },
        }));
    }
  }

  function followLink(
    event: MouseEvent<HTMLDivElement>,
    setAddress: Dispatch<SetStateAction<LiveViewAddress>>,
  ) {
    followSampleLink(
      event,
      (href) => {
        const target = sampleRouteAddress(webBase, href, frame);
        if (!target) return false;
        setLocation(target.href);
        const url = new URL(target.href, webBase);
        const chapters = standing
          ? [...standing.earlierPeriods, ...scene.chapters]
          : scene.chapters;
        const chapter = chapters[Number(url.searchParams.get("at")) - 1];
        const id = decodeURIComponent(url.hash.slice(1));
        const record = chapters
          .flatMap(({ things }) => things)
          .find((thing) => thing.id === id || thing.aliases?.includes(id));
        if (record)
          setAddress((current) => ({
            ...current,
            open: { kind: "record", id: record.id },
          }));
        else if (chapter && standing?.earlierPeriods.includes(chapter))
          setAddress((current) => ({
            ...current,
            open: { kind: "chapter", id: chapter.id },
          }));
        else if (chapter)
          setAddress((current) => ({
            ...current,
            chapterId: chapter.id,
            zoom: 2,
            open: undefined,
          }));
        return true;
      },
      true,
    );
  }

  const routedPinReader = useSpaceStoryReader();
  const pinReader = storyPinReader(routedPinReader?.access.id, scene.reader);
  const lead = routedPinReader
    ? routedPinReader.access.role === "Owner" ||
      routedPinReader.access.role === "Admin"
    : scene.role === "owner";
  const mayWrite =
    !readOnly &&
    (routedPinReader?.writable ??
      (scene.role === "owner" || scene.role === "member")) &&
    !scene.surface;
  const writable = mayWrite && !scene.offlineWithData;
  const navigation = sampleNavigation(
    frame,
    linked?.navigate ?? navigateLocation,
    mayWrite,
  );
  const livePinRecord = goalLivePin(scene, routedPinReader?.spaceId);
  const pin = useStoryRecordPin(
    livePinRecord,
    pinReader,
    {
      readable:
        Boolean(scene.liveHref) &&
        (!scene.surface ||
          scene.surface === "read-only" ||
          Boolean(scene.offlineWithData)),
      writable,
      lead,
    },
    state === "viewer" ? colleaguePin(livePinRecord) : undefined,
  );
  const renderView = (
    address: LiveViewAddress,
    setAddress: Dispatch<SetStateAction<LiveViewAddress>>,
  ) => (
    <div
      onClick={(event) => {
        followLink(event, setAddress);
      }}
    >
      <GoalLiveView
        webBase={webBase}
        navigation={{
          ...navigation,
          onNavigate:
            linked?.navigate ??
            ((href) => {
              navigateLocation(href, setAddress);
            }),
        }}
        namespace={world.org.slug}
        spaceId={scene.spaceId}
        spaceSlug={scene.spaceId}
        goalId={scene.id}
        goalKey={scene.key ?? ""}
        pin={pin}
        scene={visibleScene}
        standing={standing}
        address={address}
        onAddressChange={setAddress}
        actors={goalLiveActors}
        phone={phone}
        shortcuts={shortcuts}
        onBack={onBack}
        onRetry={() => {
          setOnline(true);
        }}
        onNavigate={
          linked?.navigate ??
          ((href) => {
            navigateLocation(href, setAddress);
          })
        }
        onCopyLink={() => {}}
        canDecide={canDecide}
        canStepUp={(id) => {
          const ask = [
            scene.confirmation?.request,
            ...scene.asks,
            ...(scene.otherAsks ?? []),
          ].find((candidate) => candidate?.id === id);
          return scene.role === "owner" && Boolean(ask && canDecide(ask.id));
        }}
        onStepUpDecision={stepUpDecide}
        canSuggest={
          scene.role !== "viewer" &&
          !scene.surface &&
          !scene.offlineWithData &&
          !scene.ended
        }
        canAssign={
          scene.role !== "viewer" &&
          !scene.surface &&
          !scene.offlineWithData &&
          !scene.ended
        }
        stopAuthority={
          scene.role === "viewer" ||
          scene.surface ||
          scene.offlineWithData ||
          scene.ended
            ? undefined
            : scene.reader === scene.sponsor
              ? "direct"
              : "request"
        }
        onDecision={decide}
        onUndo={({ subject, optionId }) => {
          const ask = start.asks.find(
            (item) =>
              (item.request.recordId ?? item.request.id) === subject.requestId,
          );
          if (
            !ask ||
            !matchedQuestion(questionFor(start, ask), subject, optionId)
          )
            return;
          if (linked) {
            linked.decide(ask.request);
            return;
          }
          local.update((current) => ({
            ...current,
            held: current.held.filter(
              ({ answer }) =>
                answer.ask !== ask.id ||
                answer.actorId !== scene.readerId ||
                answer.optionId !== optionId ||
                !matchedQuestion(answer.question, subject, optionId),
            ),
          }));
        }}
        onSuggest={(about, text, revision, intent) => {
          if (intent === "correction") {
            setSuggestion((current) =>
              current?.receipt.stage === "read-back" &&
              current.about === about &&
              current.revision === revision &&
              current.authorId === scene.readerId &&
              !current.outdated &&
              !current.reply
                ? { ...current, reply: text }
                : current,
            );
            return;
          }
          setSentInteractively(true);
          setSuggestion({
            goalId: scene.id,
            spaceId: scene.spaceId,
            authorId: scene.readerId,
            about,
            text,
            revision,
            author: scene.reader,
            receipt: { stage: "sent", sent: sentAt },
          });
        }}
        onWithdrawSuggestion={() => {
          setSuggestion((current) =>
            current?.receipt.stage === "sent"
              ? {
                  ...current,
                  receipt: {
                    stage: "withdrawn",
                    sent: current.receipt.sent,
                    time: pickedUpAt,
                  },
                }
              : current,
          );
        }}
        catchUp={
          start.standingCatchUp
            ? {
                ...start.standingCatchUp,
                lastSeenAt: {
                  ...start.standingCatchUp.lastSeenAt,
                  allSeen: Boolean(seenScene),
                },
                onMarkAllSeen:
                  !readOnly && !linked && !scene.offlineWithData
                    ? markCatchUpSeen
                    : undefined,
              }
            : goalCatchUp(
                visibleScene,
                start,
                state,
                seenScene,
                !readOnly && !linked && !scene.offlineWithData
                  ? markCatchUpSeen
                  : undefined,
              )
        }
        answers={answers.answered}
        heldAnswers={answers.held.map(({ answer, until }) => ({
          answer,
          seconds: Math.max(1, Math.ceil((until - clock) / 1000)),
        }))}
        receipt={receipt}
        suggestion={suggestion}
        initialSuggestion={state === "suggest"}
        initialMode={
          ["outline", "canvas-fit"].includes(state) ||
          (standing &&
            (state === "standing-outline" || state === "standing-phone"))
            ? "outline"
            : undefined
        }
        playback={playback}
        focusedDecision={
          focusedState &&
          focused && {
            view: focusedState,
            namespace: world.org.slug,
            navigation,
            requestId: focusedRequestId ?? focused.id,
            targetId: scene.id,
            spaceId: scene.spaceId,
            spaceSlug: scene.spaceId,
            phone,

            canDecide:
              focusedAsk?.request.id === focused.id && canDecide(focusedAsk.id),
            online: true,
            inboxHref: frame.accountLinks?.personal.inbox ?? stepUpLinks.inbox,
            onBack,
            onDecide: stepUpDecide,
            onRetract: () => {},
            onUndo: () => {},
          }
        }
      />
      {location && (
        <output aria-live="polite" hidden>
          {location}
        </output>
      )}
    </div>
  );
  const view = (
    <StoryAddress key={back ? "back" : "live"} openAddress={openAddress}>
      {renderView}
    </StoryAddress>
  );

  if (focused) return view;
  if (!linked && state.startsWith("catch-up") && location === scene.goalHref) {
    return (
      <GoalStory
        state="active"
        phone={phone}

        initialCheck="C-1"
        onExit={() => {
          setLocation(undefined);
        }}
      />
    );
  }
  const framed = (
    <FrameWebBase.Provider value={webBase}>
      <SampleAppFrame
        {...frame}
        area="spaces"
        spaceId={neutral ? undefined : space.id}
        section={neutral ? undefined : "goals"}
        counts={
          routedFrame?.counts ??
          (standing
            ? frame.counts
            : sampleCounts(scene.asks.length, frame.spaces))
        }
        spaces={
          routedFrame?.spaces ??
          (standing
            ? frame.spaces
            : frame.spaces.map((item) =>
                item.id === space.id
                  ? { ...item, waiting: scene.asks.length }
                  : item,
              ))
        }
        breadcrumb={
          neutral
            ? undefined
            : {
                ancestors: [
                  { label: space.name, href: space.href },
                  { label: "Goals", href: space.href + "/goals" },
                  ...(standing
                    ? []
                    : [
                        {
                          label: scene.goal,
                          href: scene.canonicalHref ?? scene.goalHref,
                        },
                      ]),
                ],
                current: "Live view",
              }
        }
        onNavigate={linked?.navigate ?? navigateLocation}
        singleKeyShortcuts={shortcuts}
        onSingleKeyShortcutsChange={setShortcuts}
        scrollPhoneWorkspace
        phonePage={phone ? "full" : undefined}
        onSignOut={() => {
          setLocation(routePath("sign_in"));
        }}
      >
        {view}
      </SampleAppFrame>
    </FrameWebBase.Provider>
  );
  return (
    <SpaceStoryLinks navigate={linked?.navigate ?? navigateLocation}>
      {framed}
    </SpaceStoryLinks>
  );
}

export const GoalLiveStory = withStoryPins(GoalOutlineStory);
