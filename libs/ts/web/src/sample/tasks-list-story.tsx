"use client";

import { useTranslations } from "#translator";
import type { DecisionDetails } from "../views/spaces/requests/request";
import { isReleased } from "../capabilities";
import { everySurface, sampleNavigation } from "./frame";
import { sampleBases } from "./ways-in";
import { matchRoute, routePath } from "../routes";

import { withStoryPins } from "./story-pin-controls";
import {
  changeMemberResults,
  changeTaskWork,
  taskReviewers,
  contentWritable,
  currentSpaceAccess,
  framePerson,
  goalAfterMemberChange,
  goalOwnershipOffer,
  goalOwnershipCandidates,
  offerGoalOwnership,
  recordGoalMembershipEffects,
  spaceLead,
  taskAfterAnswers,
  taskAfterMemberChange,
  taskWithCurrentWork,
  taskAnswerControls,
  taskWaitingDelta,
  useMemberSession,
  type MemberSession,
  type SpaceAccess,
} from "./space-access";
import { useSpaceMenu } from "./space-menu";

import { JoinFlow } from "../views/agents/join-prompt/join-view";
import {
  taskDeclineDetails,
  type Tested,
} from "../views/spaces/tasks/task-page/model";
import { Pips } from "../views/spaces/tasks/task-page/frame";
import {
  checkedWords,
  type SponsorQuestion,
  type Verdict,
} from "../views/spaces/tasks/task-page/use-task";
import type { FoldPreference } from "../views/spaces/tasks/tasks-board/kanban-board";
import type { ShelfGoalRecord } from "../views/spaces/tasks/tasks-board/shelves";
import type { GoalListGoal } from "../views/spaces/goals/goals-list/goals-list-model";
import type { Task } from "../views/spaces/tasks/tasks-list/tasks-list-model";
import {
  orderedTasks,
  TaskPromptDock,
  TasksListView,
  type TasksListAddress,
  type TasksListViewProps,
} from "../views/spaces/tasks/tasks-list/tasks-list-view";
import { SampleAppFrame } from "./frame-search";
import {
  SpaceStoryLinks,
  type TaskEvidence,
  useRoutedSpaceFrame,
  useSpaceStoryNavigation,
} from "./space-story-route";
import { Button } from "@lorebay/ui/button";
import { IconButton } from "@lorebay/ui/icon-button";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import { Modal } from "@lorebay/ui/space-list";
import { PhoneSheet, PhoneSheetContent } from "@lorebay/ui/phone-sheet";
import { ConfirmDialogPresence } from "../shell/confirm-dialog-presence";
import { viewStateKey } from "../shell/route-navigation";
import { PromptCopyAction } from "../views/spaces/prompt-copy-action";
import {
  blankReviewDraft,
  ReviewSheetBody,
  type ReviewSheetBodyProps,
  type ReviewStale,
} from "../views/spaces/tasks/task-page/review-sheet";
import reviewSheetCss from "../views/spaces/tasks/task-page/review-sheet.module.css";
import type { ReviewMove } from "@lorebay/ui/review-drag";
import { world } from "@lorebay/ui/story-data";
import { Ellipsis } from "lucide-react";
import { Fragment, useEffect, useRef, useState } from "react";
import { adjustTaskWaiting, sharedFrame, spaceReaderFrame } from "./frame";
import { FileViewStory } from "./file-view-story";
import { personalSettingsLinks } from "./settings";
import { usePagedTasks } from "./paged-tasks";
import { useFileSession, type FileSession } from "./space-file-session";
import { fileHref } from "./space-files";
import { documentPlanSeats, readDocument, recordsFor } from "./task-files";
import {
  crewRequestDelta,
  goalWithCrewPayment,
  recordCrewPayment,
} from "./crew-request-session";
import { GoalStory } from "./goal-story";
import {
  AskForReview,
  AskSponsorDialog,
  CancelTaskDialog,
} from "../views/spaces/tasks/task-page/decision-dialogs";
import { DirectoryStory } from "./directory-story";
import { GoalTermsOwner, goalWithFileTombstones } from "./goal-findings";
import { goalMapSample } from "./goal-map";
import { addressedGoal, listGoalFixtures } from "./space-goals";
import {
  applyVerdict,
  crewAgentNames,
  fixtureState,
  listTaskFixtures,
  mayGiveTaskVerdict,
  reviewPermissions,
  taskWithRecordedVerdict,
  webTaskVerdict,
  withTaskResult,
  withTaskVerdict,
  crewTaskResultHistory,
  type TaskAuthority,
  type TaskResultHistory,
} from "./space-tasks";
import {
  addressedSample,
  compactTaskPrompt,
  TaskRecordStory,
} from "./task-story";
import { taskSample } from "./task";
import { joinTools } from "./people";
import { orgPath } from "./spaces";

const opened: Record<string, string> = {
  panel: "T-19",
  "waiting-panel": "T-22",
  "two-waiters": "T-22",
  "other-panel": "T-61",
  "working-panel": "T-67",
  "ops-working": "T-41",
  "failed-panel": "T-29",
  "failed-sponsor": "T-29",
  "quiet-panel": "T-65",
  "planned-panel": "T-68",
  "delivered-panel": "T-51",
  "canceled-panel": "T-33",
  returned: "T-19",
  "returned-sponsor": "T-66",
  "other-review": "T-62",
  "miles-review": "T-63",
  "own-agent-review": "T-64",
  "review-refused": "T-64",
  "change-request": "T-19",
  "decline-result": "T-19",
};

const shelfGoalStates: Record<
  NonNullable<GoalListGoal["health" | "finished"]> | "New",
  ShelfGoalRecord["state"]
> = {
  "On track": "on",
  "Off track": "off",
  "At risk": "risk",
  "Update missing": "missing",
  "Blocked goal": "blocked",
  Proposed: "proposed",
  New: "new",
  Achieved: "achieved",
  Dropped: "dropped",
};

const verdictWords: Record<Verdict, string> = {
  accepted: "accepted",
  changes: "returned",
  declined: "declined",
};

function availability(state: string): TasksListViewProps["state"] {
  if (state === "not-found") return "unknown";
  if (state === "no-access" || state === "loading" || state === "offline")
    return state;
  return "ready";
}

export type TaskListOrigin = TasksListAddress & {
  folds?: FoldPreference;
  viewedVersions?: ReadonlyMap<string, number | undefined>;
};

function SampleReviewBody({
  chosen,
  ...props
}: Omit<ReviewSheetBodyProps, "draft" | "onDraftChange"> & {
  chosen: Verdict;
}) {
  const [draft, setDraft] = useState(() => blankReviewDraft("", chosen));
  return <ReviewSheetBody {...props} draft={draft} onDraftChange={setDraft} />;
}

interface TaskStoryData {
  tasks: readonly Task[];
  results: TaskResultHistory;
}

function TasksListScenario({
  state: story,
  addressedSpace,
  roomTasks,
  evidenceFor,
  onOpenEvidence,
  restoredAddress,
  routedFiles,
  sentQuestions,

  phone = false,
  access: incomingAccess,
  memberSession,
  outcomeStatus,
  onBack,
}: {
  state: string;
  addressedSpace?: string;
  roomTasks?: readonly Task[];
  evidenceFor?: (task: Task) => TaskEvidence | undefined;
  onOpenEvidence?: (href: string, address: TaskListOrigin) => void;
  restoredAddress?: TaskListOrigin;
  routedFiles?: FileSession;
  sentQuestions?: (task: Task) => readonly SponsorQuestion[];

  phone?: boolean;
  access?: SpaceAccess;
  memberSession?: MemberSession;
  outcomeStatus?: "returned" | "returned-and-failed" | "live";
  onBack?: () => void;
}) {
  const t = useTranslations();
  const state = story.replace(/^board-/, "");
  const space = addressedSpace ?? (state === "ops-working" ? "ops" : "crew");
  const viewerFixture = state === "viewer" || state === "empty-viewer";
  const board = story.includes("board");
  const paged = story === "worst-case" || story === "reviews-41";
  const map =
    state === "map"
      ? goalMapSample("G-1")
      : state === "map-none"
        ? goalMapSample("G-301")
        : undefined;
  const goal = map && { key: map.goal.key, title: map.goal.title };
  const scopeTasks = (records: readonly Task[]) =>
    goal ? records.filter((task) => task.goal === goal.key) : records;
  const [status, setStatus] = useState(() =>
    incomingAccess?.availability === "offline"
      ? "offline"
      : availability(state),
  );
  const ownMemberSession = useMemberSession();
  const session = memberSession ?? ownMemberSession;
  const access = currentSpaceAccess(
    {
      organizationCeiling: incomingAccess?.organizationCeiling,
      id:
        incomingAccess?.id ??
        (viewerFixture
          ? "dana"
          : state === "failed-sponsor"
            ? "miles"
            : "elena"),
      role:
        incomingAccess?.role ??
        (viewerFixture
          ? "Viewer"
          : state === "review-refused" || state === "failed-sponsor"
            ? "Contributor"
            : "Owner"),
      availability:
        status === "offline" || status === "offline-empty"
          ? "offline"
          : incomingAccess?.availability === "read-only" ||
              state === "read-only"
            ? "read-only"
            : "ready",
    },
    session,
  );
  const viewer = access.role === "Viewer";
  const reader = framePerson(access.id)?.name ?? world.me.name;
  const ownFiles = useFileSession();
  const fileSession = routedFiles ?? ownFiles;
  const fileRecords = fileSession.records;
  const linkedFindings = session.findings;
  const canAct = contentWritable(access) && status === "ready";
  const crewRequests =
    space === "crew" ? session.state?.crewRequests : undefined;
  const savedGoals =
    linkedFindings.collection(space)?.goals ??
    (space === "crew" ? session.state?.goalRecords : undefined) ??
    listGoalFixtures("default", canAct, space, reader, access.id);
  function effectiveGoal(goal: GoalListGoal) {
    const saved = linkedFindings.read(goal) ?? goal;
    return space === "crew"
      ? goalWithCrewPayment(
          goalAfterMemberChange(saved, session.state, reader, access.id),
          access,
          crewRequests,
        )
      : saved;
  }
  const goalsByKey = new Map(
    savedGoals.map((goal) => [goal.key, effectiveGoal(goal)]),
  );
  const unavailableReason =
    access.availability === "offline"
      ? "You’re offline."
      : access.availability === "read-only"
        ? "Read-only. Ask Jordan Ellis."
        : undefined;
  const authority: TaskAuthority = {
    name: reader,
    role: access.role,
    writable: canAct,
  };
  const resultReviewers = taskReviewers(space, reader, session.state);
  const [initialTasks] = useState(() => {
    const initial = scopeTasks(
      roomTasks ??
        listTaskFixtures(
          story === "worst-case" ? "worst-case-paged" : state,
          authority,
          addressedSpace,
        ),
    );
    if (state === "unopened")
      return initial.map((task) =>
        task.key === "T-51"
          ? {
              ...task,
              unopened: true,
              pastDone: true,
              age: "9 d",
              minutes: 12_960,
            }
          : task,
      );
    if (state === "subtasks") {
      const parent = initial.find(({ key }) => key === "T-67")?.id;
      return initial.map((task) =>
        ["T-22", "T-43", "T-68", "T-44"].includes(task.key)
          ? { ...task, parentId: parent }
          : task,
      );
    }
    return state === "accept"
      ? initial.map((task) =>
          task.key === "T-19"
            ? applyVerdict(task, "accepted", authority)
            : task,
        )
      : initial;
  });
  const [{ tasks: localTasks, results: localResults }, setData] =
    useState<TaskStoryData>(() => ({ tasks: initialTasks, results: {} }));
  const savedTasks = roomTasks ? scopeTasks(roomTasks) : localTasks;
  const results =
    space === "crew" && roomTasks
      ? crewTaskResultHistory(session.state?.results)
      : space === "crew" || memberSession
        ? (session.state?.results ?? {})
        : localResults;
  const reviewFiles = recordsFor("review", false);
  const tasks = savedTasks.map((source) => {
    const title = source.goal ? goalsByKey.get(source.goal)?.title : undefined;
    const savedTask = title ? { ...source, goalLabel: title } : source;
    const task =
      space === "crew" || memberSession
        ? taskAfterMemberChange(
            taskAfterAnswers(
              taskWithRecordedVerdict(savedTask, results, authority),
              session.state,
            ),
            session.state,
          )
        : taskWithCurrentWork(savedTask, session.state);
    const permissions = reviewPermissions(task, authority);
    if (space !== "crew" || task.group !== "review" || !task.result)
      return { ...task, ...permissions };

    const stored = fileRecords[fileHref(task.result, task.key)];
    const version = task.version ?? 1;
    const copy = stored?.versions.find((item) => item.result === version);
    if (stored && (stored.removed || stored.preview || !copy || copy.deleted))
      return { ...task, ...permissions, cover: null };

    const file = reviewFiles.find(({ filename }) => filename === task.result);
    const planSeats =
      task.key === "T-19" && file
        ? documentPlanSeats(readDocument(file, copy?.basis ?? version))
        : undefined;
    return { ...task, ...permissions, planSeats };
  });
  const [address, setAddress] = useState<TasksListAddress>(
    (): TasksListAddress => {
      if (restoredAddress) return restoredAddress;
      const next: TasksListAddress = {
        mode: map ? "map" : board ? "board" : "list",
        groupBy: state === "agent" || state === "goal" ? state : "status",
        query: state === "no-match" ? "budget handoff" : "",
        filters: outcomeStatus
          ? outcomeStatus === "live"
            ? { group: ["working", "waiting"] }
            : outcomeStatus === "returned-and-failed"
              ? { status: ["returned", "failed"] }
              : { group: ["returned"] }
          : state === "burst"
            ? { group: ["planned"] }
            : state === "one-group" || state === "fold"
              ? { group: ["review"] }
              : {},
        sort: "priority",
      };
      const first =
        !board &&
        !phone &&
        !paged &&
        state !== "result-fold" &&
        !state.startsWith("map")
          ? orderedTasks(tasks, next, reader).find(
              ({ waiter }) => waiter === reader,
            )
          : undefined;
      return { ...next, record: opened[state] ?? first?.key };
    },
  );
  const pagedTasks = usePagedTasks(tasks, address, reader, access.id);
  const [folds, setFolds] = useState<FoldPreference>(
    restoredAddress?.folds ?? {},
  );
  const [viewedVersions, setViewedVersions] = useState<
    ReadonlyMap<string, number | undefined>
  >(restoredAddress?.viewedVersions ?? new Map());
  const viewed = new Set(
    tasks
      .filter(
        ({ key, version }) =>
          viewedVersions.has(key) && viewedVersions.get(key) === version,
      )
      .map(({ key }) => key),
  );
  const viewedResults = tasks.flatMap((task) =>
    viewed.has(task.key) && task.version !== undefined
      ? [
          {
            spaceId: task.spaceId,
            taskId: task.id,
            taskKey: task.key,
            version: task.version,
          },
        ]
      : [],
  );
  const queuedKey = state === "result-fold" ? "T-69" : "T-19";
  const [queued, setQueued] = useState(
    state === "changes" || state === "result-fold",
  );
  const [receipt, setReceipt] = useState<string>();
  const [retryQuestion, setRetryQuestion] = useState<Task>();
  const [settled, setSettled] = useState(
    state === "accept" ? "T-19" : undefined,
  );
  const [decision, setDecision] = useState<
    | {
        key: string;
        move: ReviewMove | "decline";
        version: number;
        status: Task["status"];
        waiter: string | undefined;
        lastVerdict: object | undefined;
        error?: string;
      }
    | undefined
  >(() => {
    if (state !== "change-request" && state !== "decline-result")
      return undefined;
    const task = tasks.find(({ key }) => key === "T-19");
    if (!task || task.version === undefined) return undefined;
    return {
      key: task.key,
      move: state === "change-request" ? "changes" : "decline",
      version: task.version,
      status: task.status,
      waiter: task.waiter,
      lastVerdict: task.href
        ? results[task.href]?.[task.version]?.decision
        : undefined,
    };
  });
  const [cancelTask, setCancelTask] = useState<string>();
  const recordRoot = useRef<HTMLDivElement>(null);
  const [join, setJoin] = useState(false);
  const [joinView, setJoinView] = useState<"prompt" | "connect">("connect");
  const [server, setServer] = useState("");
  const [toolId, setToolId] = useState<string>();
  const tools = joinTools(server);
  const [connected, setConnected] = useState(false);
  const [shortcuts, setShortcuts] = useState(true);
  const [location, setLocation] = useState<string>();
  const routedFrame = useRoutedSpaceFrame();
  const [, navigateStory] = useSpaceStoryNavigation();
  const frame = {
    ...sharedFrame,
    ...routedFrame,
  };
  const baseReaderFrame =
    viewer ||
    state === "failed-sponsor" ||
    Boolean(incomingAccess) ||
    !spaceLead(access)
      ? spaceReaderFrame(frame, {
          space,
          lead:
            state === "failed-sponsor" && !incomingAccess
              ? true
              : spaceLead(access),
          waiting: listTaskFixtures("default").filter(
            ({ waiter }) => waiter === reader,
          ).length,
        })
      : undefined;
  const waitingDelta =
    taskWaitingDelta(initialTasks, tasks, reader) +
    (space === "crew" ? crewRequestDelta(access.id, crewRequests) : 0);
  const readerFrame = waitingDelta
    ? adjustTaskWaiting(baseReaderFrame ?? frame, space, waitingDelta)
    : baseReaderFrame;
  const spaceMenu = useSpaceMenu({
    phone,
    spaceId: space,
    spaceName: frame.spaces.find(({ id }) => id === space)?.name,

    access,
    session,
    taskReview: {
      records: savedTasks,
      results,
      onVerdict: commit,
      onTested: recordTested,
    },
    visible:
      status !== "unknown" && status !== "no-access" && status !== "loading",
    navigate: (href) => {
      setLocation(href);
    },
  });
  const selectedSpace = frame.spaces.find(({ id }) => space === id);
  const person = [world.me, ...world.people].find(
    ({ name }) => name === reader,
  );
  const unavailable = status === "unknown" || status === "no-access";
  const foldedResults =
    state === "result-fold"
      ? tasks
          .filter(
            ({ group, agent, goal, waiter }) =>
              group === "review" &&
              agent === "Harbor" &&
              goal === "G-1" &&
              waiter === reader,
          )
          .map(({ key }) => key)
      : [];
  const goals = Object.fromEntries(
    [...goalsByKey.values()].map((item): [string, ShelfGoalRecord] => [
      item.key,
      {
        id: item.id,
        key: item.key,
        spaceId: item.spaceId,
        name: item.title,
        href: item.href,
        state: shelfGoalStates[item.finished ?? item.health ?? "New"],
        checks: item.checks.map(({ id, state }) => ({
          key: id,
          state: state === "claimed" ? "says" : state,
        })),
        passed: item.checks.filter(({ state }) => state === "passed").length,
        total: item.checks.length,
        due: item.due,
        budget:
          item.budget !== undefined
            ? { used: item.spend ?? 0, cap: item.budget }
            : undefined,
      },
    ]),
  );
  const prompt =
    viewer || space === "ops" || state === "result-fold"
      ? undefined
      : state === "empty-connect" && !connected
        ? {
            kind: "connect" as const,
            onOpen: () => {
              setJoin(true);
            },
          }
        : {
            kind: "copy" as const,
            label: "Copy a prompt for Lark",
            text: `Start a task in ${selectedSpace?.id ?? "crew"}: lorebay.example.com/s/5pg7cm3w`,
          };
  const target = {
    id: space,
    name: selectedSpace?.name ?? "Crew launch",
    prompt: "Start a task in crew: lorebay.example.com/s/5pg7cm3w",
  };

  function recordTested(
    href: string,
    version: number,
    tested: readonly Tested[],
  ) {
    saveResults((current) =>
      withTaskResult(current, href, version, { tested }),
    );
  }

  function saveResults(
    change: (current: TaskResultHistory) => TaskResultHistory,
  ) {
    if (!canAct) return;
    if (space === "crew" || memberSession)
      changeMemberResults(session, access, change);
    else
      setData((current) => ({ ...current, results: change(current.results) }));
  }

  function retry() {
    if (incomingAccess?.availability !== "offline") setStatus("ready");
  }

  useEffect(() => {
    if (!settled) return;
    const timer = window.setTimeout(() => {
      setSettled(undefined);
    }, 1000);
    return () => {
      window.clearTimeout(timer);
    };
  }, [settled]);
  function commit(
    id: string,
    verdict: Verdict,
    version: number,
    note?: string,
    details?: DecisionDetails,
  ) {
    const current = tasks.find(({ key }) => key === id);
    if (
      !canAct ||
      !current?.href ||
      !mayGiveTaskVerdict(current, authority, verdict, version, note)
    )
      return false;
    const recorded = webTaskVerdict(
      verdict,
      reader,
      current.sponsor,
      note,
      details,
    );
    if (space !== "crew" && !memberSession)
      setData((prior) => ({
        ...prior,
        tasks: prior.tasks.map((task) =>
          task.key === id ? applyVerdict(task, verdict, authority, note) : task,
        ),
      }));
    saveResults((prior) => withTaskVerdict(prior, current, recorded));
    if (verdict === "accepted") setSettled(id);
    setReceipt(
      verdict === "accepted"
        ? `Accepted version ${String(version)}.`
        : verdict === "changes"
          ? `Requested changes to version ${String(version)}.`
          : `Declined version ${String(version)}.`,
    );
    return true;
  }
  function navigate(href: string) {
    const task = tasks.find(({ href: targetHref }) => href === targetHref);
    if (task) setAddress((prior) => ({ ...prior, record: task.key }));
    else setLocation(href);
  }
  const mayDecide = (task: Task) =>
    reviewPermissions(task, authority).mayReview;
  // The app's list rows carry no review flag, which would turn a Done row's dot red.
  const rows =
    address.mode === "board"
      ? tasks
      : tasks.map((task) =>
          task.status === "delivered" ? { ...task, mayReview: false } : task,
        );
  function startDecision(task: Task, move: ReviewMove | "decline") {
    if (
      task.version === undefined ||
      !mayDecide(task) ||
      !canAct ||
      (move === "accept" && !task.mayAccept) ||
      (move === "changes" && task.status === "returned")
    )
      return;
    setDecision(decisionOn(task, task.version, move));
  }
  function decisionOn(
    task: Task,
    version: number,
    move: ReviewMove | "decline",
  ) {
    return {
      key: task.key,
      move,
      version,
      status: task.status,
      waiter: task.waiter,
      lastVerdict:
        (task.href && results[task.href]?.[version]?.decision) || undefined,
    };
  }
  // The sheet drops a verdict the task no longer allows, so the refreshed review keeps its move.
  function reviewLatest(task: Task, move: ReviewMove | "decline") {
    setDecision(
      task.version === undefined || !mayDecide(task) || !canAct
        ? undefined
        : decisionOn(task, task.version, move),
    );
  }

  const pending = decision && tasks.find(({ key }) => key === decision.key);
  const recordedVerdict =
    decision && pending?.href
      ? results[pending.href]?.[decision.version]?.decision
      : undefined;
  const decisionStale = Boolean(
    decision &&
    pending &&
    (pending.version !== decision.version ||
      pending.status !== decision.status ||
      pending.waiter !== decision.waiter ||
      recordedVerdict !== decision.lastVerdict),
  );
  const decisionCurrent = Boolean(decision && pending?.href && !decisionStale);
  const reviewStale: ReviewStale | undefined =
    decision && pending && decisionStale
      ? {
          message:
            pending.version !== decision.version
              ? `Nothing was recorded. ${
                  pending.version === undefined
                    ? "A newer result version is available."
                    : `The result is at version ${String(pending.version)}.`
                } The answer was for version ${String(decision.version)}.`
              : recordedVerdict
                ? `Nothing new was recorded. ${pending.key} was already ${verdictWords[recordedVerdict.verdict]} by ${recordedVerdict.actor}.`
                : `Nothing was recorded. ${pending.key} changed while you were reviewing it.`,
          latestLabel:
            pending.version === undefined
              ? "Review latest version"
              : `Review version ${String(pending.version)}`,
          onLatest: () => {
            reviewLatest(pending, decision.move);
          },
        }
      : undefined;
  const decisionSample =
    pending &&
    addressedSample(
      taskSample(
        fixtureState(pending),
        phone,

        false,
        false,
        [],
      ),
      pending,
      reader,
      space,
    );
  const tested =
    decision &&
    ((pending?.href
      ? results[pending.href]?.[decision.version]?.tested
      : undefined) ??
      (decision.version === 1
        ? decisionSample?.earlierTested
        : decisionSample?.tested));
  const addressedRoute = location
    ? matchRoute(new URL(location, sampleBases.web).pathname)
    : undefined;
  const addressedKey =
    addressedRoute?.id === "goal" &&
    addressedRoute.params.namespace === world.org.slug &&
    addressedRoute.params.space === space
      ? addressedRoute.params.key
      : undefined;
  const addressed =
    location &&
    ((addressedKey
      ? savedGoals.find(({ key }) => key === addressedKey)
      : undefined) ??
      addressedGoal(location, canAct, reader, undefined, access.id));
  const linkedGoal = addressed ? effectiveGoal(addressed) : undefined;
  if (spaceMenu.route) return spaceMenu.route;
  if (location === orgPath)
    return (
      <DirectoryStory
        state="default"

        phone={phone}
        access={access}
        memberSession={session}
      />
    );
  if (location?.startsWith(orgPath + "/" + space + "/files/")) {
    return (
      <FileViewStory
        key={location}
        state="default"

        phone={phone}
        recordHref={location}
        fileSession={fileSession}
        goalSession={linkedFindings}
        taskReview={{
          records: savedTasks,
          results,
          onVerdict: commit,
          onTested: recordTested,
        }}
        memberSession={session}
        routed={
          selectedSpace
            ? {
                space: selectedSpace,
                access,
                tasks,
                navigate,
                inlineCollection: true,
              }
            : undefined
        }
        context={{
          authority,
          readOnly: access.availability === "read-only",
          offline: status === "offline",
          onRetry: retry,
        }}
        origin={{
          label: "Back to task",
          onBack: () => {
            setLocation(undefined);
          },
        }}
      />
    );
  }
  if (linkedGoal)
    return (
      <GoalTermsOwner.Provider
        value={linkedFindings.owner(
          linkedGoal,
          reader,
          canAct,
          (id) => {
            if (space === "crew" || memberSession)
              offerGoalOwnership(session, access, linkedGoal, id);
          },
          (before, after) => {
            recordGoalMembershipEffects(session, access, before, after, tasks);
          },
          space === "crew" || memberSession
            ? goalOwnershipCandidates(session, access)
            : [],
          access.id,
        )}
      >
        <GoalStory
          recordAccess={access}
          requestMembers={session.state}
          key={linkedGoal.key}
          state={linkedGoal.key === "G-4" ? "target" : "default"}

          phone={phone}
          record={goalWithFileTombstones(
            { ...linkedGoal, mayCheck: canAct && linkedGoal.mayCheck },
            fileRecords,
          )}
          paymentHistory={
            linkedGoal.key === "G-1" ? crewRequests?.payment : undefined
          }
          paymentTransfer={
            linkedGoal.key === "G-1"
              ? crewRequests?.transfers["R-33"]
              : undefined
          }
          onPaymentRecorded={(verb, reason) => {
            if (
              space === "crew" &&
              canAct &&
              linkedGoal.request?.id === "R-33" &&
              linkedGoal.request.mayDecide
            )
              recordCrewPayment(session, access, verb, reason);
          }}
          recordViewer={
            person ? { ...person } : { ...frame.viewer, name: reader }
          }
          recordFrame={readerFrame}
          ownership={
            space === "crew" || memberSession
              ? goalOwnershipOffer(session, access, linkedGoal)
              : undefined
          }
          onCheckRecorded={(check) => {
            linkedFindings.save(linkedGoal, check, access.id);
          }}
          onRecordLink={(href) => {
            if (!href.startsWith(orgPath + "/" + space + "/files/"))
              return false;
            navigate(href);
            return true;
          }}
          onExit={() => {
            setLocation(undefined);
          }}
        />
      </GoalTermsOwner.Provider>
    );
  const navigation = sampleNavigation(
    { ...frame, ...(routedFrame ?? readerFrame) },
    navigate,
    canAct,
  );
  const mapped =
    address.mode === "map" &&
    Boolean(goal && map) &&
    isReleased("goal_map", navigation.released);
  const phonePrompt =
    phone &&
    canAct &&
    !mapped &&
    !!tasks.length &&
    !tasks.some(({ key }) => key === address.record) &&
    prompt ? (
      <TaskPromptDock prompt={prompt} />
    ) : undefined;
  const framed = (
    <SampleAppFrame
      origin={{ access, phone }}
      {...frame}
      {...(routedFrame ?? readerFrame)}
      area="spaces"
      section={unavailable ? undefined : "tasks"}
      spaceId={unavailable ? undefined : space}
      viewer={
        routedFrame?.viewer ??
        (person
          ? {
              name: person.name,
              email: person.email,
              initial: person.initial,
            }
          : frame.viewer)
      }
      breadcrumb={
        unavailable
          ? undefined
          : {
              ancestors: [
                {
                  label: selectedSpace?.name ?? "Spaces",
                  href: selectedSpace?.href ?? orgPath,
                },
              ],
              current: "Tasks",
            }
      }
      onNavigate={routedFrame ? navigateStory : navigate}
      {...spaceMenu.frame(
        (routedFrame ?? readerFrame ?? frame).spaces,
        routedFrame ? navigateStory : navigate,
      )}
      settingsNavigation={
        routedFrame
          ? {
              sidebar: null,
              current: false,
              onOpenMe: () => {
                navigateStory(personalSettingsLinks.settings);
              },
            }
          : undefined
      }
      onCreateSpace={() => {
        setLocation(orgPath + "/new");
      }}
      singleKeyShortcuts={shortcuts}
      onSingleKeyShortcutsChange={setShortcuts}

      spacePageLayout
      scrollPhoneWorkspace
      phoneWorkspaceFooter={phonePrompt}
      onSignOut={() => {
        setLocation(routePath("sign_in"));
      }}
    >
      {({ compact }) => (
        <div
          ref={recordRoot}
          data-destination={location}
          style={{ display: "contents" }}
        >
          {onBack && (
            <Button
              variant="ghost"
              size={phone ? "touch" : "lg"}
              onClick={onBack}
            >
              Back to file
            </Button>
          )}
          {spaceMenu.overlay}
          <TasksListView
            navigation={navigation}
            namespace={world.org.slug}
            spaceId={space}
            spaceSlug={
              matchRoute(selectedSpace?.href ?? "")?.params.space ?? space
            }
            phone={phone}
            workspaceDock={compact && Boolean(phonePrompt)}

            reader={reader}
            readerId={access.id}
            state={status}
            blockedReason={
              access.availability === "read-only"
                ? "This space is read-only."
                : undefined
            }
            tasks={rows}
            sample={
              !goal && !tasks.length
                ? listTaskFixtures("default").filter(({ key }) =>
                    ["T-22", "T-19", "T-67"].includes(key),
                  )
                : undefined
            }
            agentNames={crewAgentNames}
            goals={goals}
            goal={goal}
            map={map}
            address={address}
            prompt={prompt}
            receipt={receipt}
            folds={folds}
            initiallyFolded={state === "folded"}
            previewDrag={
              state === "drag-done" || state === "drag-returned"
                ? {
                    taskKey: "T-19",
                    target: state === "drag-done" ? "done" : "agents",
                  }
                : undefined
            }
            settled={settled}
            canUseVerdicts={canAct}
            initialReviewExpanded={state === "fold" || state === "reviews-41"}
            dataChanges={queued ? 1 : undefined}
            unseen={
              queued && !viewed.has(queuedKey)
                ? new Set([queuedKey])
                : undefined
            }
            foldedResults={foldedResults}
            viewed={viewedResults}
            checked={
              state === "result-fold"
                ? { "T-19": ["passed", "passed", "unchecked"] }
                : undefined
            }
            {...(paged && pagedTasks)}
            onAddress={setAddress}
            onFolds={setFolds}
            onRetry={retry}
            onBack={() => {
              setLocation(orgPath);
            }}
            onChanges={() => {
              setQueued(false);
              setAddress((prior) => ({
                ...prior,
                record: queuedKey,
              }));
            }}
            onOpen={(id) => {
              const task = tasks.find(({ key }) => key === id);
              if (!task) return;
              setViewedVersions((prior) =>
                new Map(prior).set(id, task.version),
              );
            }}
            onDecision={(key, move) => {
              const task = tasks.find((item) => item.key === key);
              if (task?.group === "review") startDecision(task, move);
            }}
            onAcceptBatch={
              canAct
                ? (bindings) => {
                    const ids = new Set(bindings.map(({ taskKey }) => taskKey));
                    if (
                      bindings.some(
                        (binding) =>
                          !viewedResults.some(
                            (seen) =>
                              seen.spaceId === binding.spaceId &&
                              seen.taskId === binding.taskId &&
                              seen.taskKey === binding.taskKey &&
                              seen.version === binding.version,
                          ) ||
                          !tasks.some(
                            (task) =>
                              task.id === binding.taskId &&
                              task.spaceId === binding.spaceId &&
                              task.key === binding.taskKey &&
                              task.version === binding.version &&
                              task.group === "review" &&
                              task.mayAccept,
                          ),
                      )
                    )
                      return;
                    const accepted = tasks
                      .filter(({ key }) => ids.has(key))
                      .map(
                        (task) =>
                          [
                            task,
                            webTaskVerdict("accepted", reader, task.sponsor),
                          ] as const,
                      );
                    if (space !== "crew")
                      setData((prior) => ({
                        ...prior,
                        tasks: prior.tasks.map((task) =>
                          ids.has(task.key)
                            ? applyVerdict(task, "accepted", authority)
                            : task,
                        ),
                      }));
                    saveResults((current) =>
                      accepted.reduce(
                        (next, [task, verdict]) =>
                          withTaskVerdict(next, task, verdict),
                        current,
                      ),
                    );
                    setReceipt(`Accepted ${String(ids.size)} results.`);
                  }
                : undefined
            }
            renderRecordActions={(task) =>
              (task.status === "accepted" ||
                (task.status === "delivered" && !board)) &&
              canAct &&
              mayDecide(task) ? (
                <Menu presentation={phone ? "sheet" : "popover"}>
                  <MenuTrigger
                    render={
                      <IconButton icon={Ellipsis} label="More task actions" />
                    }
                  />
                  <MenuContent aria-label="More task actions">
                    <MenuItem
                      onSelect={() => {
                        startDecision(task, "changes");
                      }}
                    >
                      Request changes…
                    </MenuItem>
                    <MenuItem
                      onSelect={() => {
                        startDecision(task, "decline");
                      }}
                    >
                      Decline…
                    </MenuItem>
                  </MenuContent>
                </Menu>
              ) : undefined
            }
            renderRecordFooter={(task) => {
              if (
                task.status === "delivered" &&
                canAct &&
                mayDecide(task) &&
                !board
              ) {
                return (
                  <>
                    {task.mayAccept && (
                      <Button
                        size={phone ? "touch" : "lg"}
                        variant="primary"
                        onClick={() => {
                          startDecision(task, "accept");
                        }}
                      >
                        Accept version {task.version}
                      </Button>
                    )}
                    {reader === task.sponsor && resultReviewers.length > 0 && (
                      <AskForReview
                        phone={phone}
                        reviewers={resultReviewers}
                        onSelect={(reviewer) => {
                          const target = tasks.find(
                            ({ key }) => key === task.key,
                          );
                          if (
                            task.version === undefined ||
                            target?.version !== task.version ||
                            target.status !== "delivered" ||
                            target.sponsor !== reader ||
                            !resultReviewers.includes(reviewer)
                          )
                            return;
                          changeTaskWork(session, access, target, {
                            kind: "review",
                            version: task.version,
                            reviewer,
                          });
                          setReceipt(
                            `Asked ${reviewer} to review version ${String(task.version)}.`,
                          );
                        }}
                      />
                    )}
                  </>
                );
              }
              if (task.status === "returned") {
                if (!canAct || !mayDecide(task)) return undefined;
                const size = phone ? "touch" : "lg";
                const accept = task.mayAccept && (
                  <Button
                    variant="primary"
                    size={size}
                    onClick={() => {
                      startDecision(task, "accept");
                    }}
                  >
                    Accept version {task.version}
                  </Button>
                );
                const decline = (
                  <Button
                    size={size}
                    onClick={() => {
                      startDecision(task, "decline");
                    }}
                  >
                    Decline…
                  </Button>
                );
                return (
                  <>
                    {accept}
                    {decline}
                  </>
                );
              }
              if (
                (task.status === "failed" || task.status === "working") &&
                reader !== task.sponsor &&
                canAct
              ) {
                const sponsor = task.sponsor.split(" ")[0] ?? task.sponsor;
                const label =
                  task.status === "working"
                    ? `Ask ${sponsor} to stop ${task.agent}`
                    : `Ask ${sponsor} to start a new task`;
                const topic = task.status === "working" ? "stop" : "retry";
                const sent =
                  task.href &&
                  session.state?.taskWork?.[task.href]?.questions?.some(
                    (question) =>
                      question.by === reader &&
                      question.recipient === task.sponsor &&
                      question.topic === topic,
                  );
                return sent ? (
                  <span role="status">Question sent to {task.sponsor}</span>
                ) : (
                  <>
                    <Button
                      size={phone ? "touch" : "lg"}
                      variant="primary"
                      onClick={() => {
                        setRetryQuestion(task);
                      }}
                    >
                      {label}
                    </Button>
                    {retryQuestion?.key === task.key && (
                      <AskSponsorDialog
                        phone={phone}
                        sponsor={task.sponsor}
                        subject={label}
                        onClose={() => {
                          setRetryQuestion(undefined);
                        }}
                        onSend={(words) => {
                          if (!words.trim()) return;
                          changeTaskWork(session, access, task, {
                            kind: "question",
                            topic,
                            words,
                          });
                          setRetryQuestion(undefined);
                        }}
                      />
                    )}
                  </>
                );
              }
              const copy = compactTaskPrompt(task, reader);
              const canCancel =
                canAct &&
                task.status === "quiet" &&
                (reader === task.sponsor || spaceLead(access));
              const cancel = canCancel && (
                <Button
                  data-cancel-task=""
                  size={phone ? "touch" : "lg"}
                  variant="ghost"
                  onClick={() => {
                    setCancelTask(task.key);
                  }}
                >
                  Cancel task…
                </Button>
              );
              return copy ? (
                <PromptCopyAction
                  key={viewStateKey(task.key, copy.text)}
                  {...copy}
                  disabled={!canAct}
                  variant="primary"
                  size={phone ? "touch" : "lg"}
                  fallbackLabel="Selected task prompt to copy by hand"
                  render={(action, fallback) => (
                    <>
                      {action}
                      {phone && fallback}
                      {cancel}
                      {!phone && fallback}
                    </>
                  )}
                />
              ) : (
                cancel
              );
            }}
            renderRecord={(task, close) => {
              const evidence = evidenceFor?.(task);
              return (
                <Fragment key={task.key}>
                  <TaskRecordStory
                    state={fixtureState(task)}
                    compact={address.mode === "board" ? "board" : "list"}
                    availability={access.availability}
                    unavailableReason={unavailableReason}
                    phone={phone}

                    task={task}
                    reader={reader}
                    space={space}
                    canAct={canAct}
                    canReview={canAct && mayDecide(task)}
                    canAccept={canAct && Boolean(task.mayAccept)}
                    resultVersions={task.href ? results[task.href] : undefined}
                    fileRecords={fileRecords}
                    sentQuestions={sentQuestions?.(task)}
                    workSession={session}
                    workAccess={access}
                    taskFiles={evidence?.files}
                    submittedHref={evidence?.href}
                    onTestedChange={(version, tested) => {
                      if (task.href) recordTested(task.href, version, tested);
                    }}
                    navigate={(href) => {
                      if (onOpenEvidence && evidence?.href === href)
                        onOpenEvidence(href, {
                          ...address,
                          folds,
                          viewedVersions,
                        });
                      else navigate(href);
                    }}
                    onClose={close}
                    answer={taskAnswerControls(
                      session,
                      savedTasks.find(({ key }) => key === task.key) ?? task,
                      task,
                      canAct
                        ? access
                        : { ...access, availability: "read-only" },
                    )}
                    onVerdict={(verdict, version, note, details) =>
                      commit(task.key, verdict, version, note, details)
                    }
                  />
                  <ConfirmDialogPresence
                    selection={
                      canAct &&
                      task.key === cancelTask &&
                      task.status === "quiet" &&
                      (reader === task.sponsor || spaceLead(access))
                        ? task
                        : undefined
                    }
                    presentation={phone ? "sheet" : "dialog"}
                  >
                    {(task, presence) => (
                      <CancelTaskDialog
                        presence={presence}
                        focusRoot={recordRoot}
                        phone={phone}
                        agent={task.agent}
                        sponsor={task.sponsor}
                        sponsorIsViewer={reader === task.sponsor}
                        onCancel={() => {
                          setCancelTask(undefined);
                        }}
                        onConfirm={(reason) => {
                          if (!reason.trim()) return;
                          changeTaskWork(session, access, task, {
                            kind: "cancel",
                            reason,
                            at: Date.now(),
                          });
                          setReceipt(`Canceled ${task.title}.`);
                          setCancelTask(undefined);
                        }}
                      />
                    )}
                  </ConfirmDialogPresence>
                </Fragment>
              );
            }}
            connect={
              join && (
                <JoinFlow
                  targets={[target]}
                  target={target}
                  namespace="Rowanfield"
                  phone={phone}
                  primary
                  connected={connected}
                  offline={status === "offline"}
                  released={everySurface}

                  view={joinView}
                  tools={tools}
                  tool={tools.find(({ id }) => id === toolId)}
                  connection={connected ? "connected" : "ready"}
                  onTargetChange={() => undefined}
                  onConnect={() => {
                    setJoinView("connect");
                  }}
                  onToolChange={setToolId}
                  onShowMessage={setToolId}
                  onConnectStart={() => {
                    setConnected(true);
                    setJoinView("prompt");
                  }}
                  onAdmin={() => {
                    setLocation(
                      routePath("namespace_settings", {
                        namespace: "rowanfield",
                      }),
                    );
                  }}
                  onCheck={() => {
                    setConnected(true);
                  }}
                  onViewChange={setJoinView}
                  server={server}
                  onServerChange={setServer}
                  onClose={() => {
                    setJoin(false);
                  }}
                />
              )
            }
          />
          {decision &&
            pending &&
            (() => {
              const chosen =
                decision.move === "accept"
                  ? "accepted"
                  : decision.move === "changes"
                    ? "changes"
                    : "declined";
              const body = (
                <SampleReviewBody
                  key={`${pending.key}:${String(decision.version)}:${decision.move}`}
                  version={decision.version}
                  agent={pending.agent}
                  chosen={chosen}
                  mayAccept={pending.mayAccept}
                  mayRequestChanges={pending.status !== "returned"}
                  authority={
                    decisionSample?.acceptanceAuthority ??
                    "An owner or admin of this space may accept it."
                  }
                  currentTaskKey={pending.key}
                  checks={{
                    pips: tested?.length ? <Pips items={tested} /> : undefined,
                    words: tested?.length
                      ? checkedWords(tested, t)
                      : "None stated",
                    content: tested?.length ? (
                      <ul>
                        {tested.map((item) => (
                          <li key={item.id}>{item.title}</li>
                        ))}
                      </ul>
                    ) : undefined,
                  }}
                  stale={reviewStale}
                  error={decision.error}
                  phone={phone}
                  onSubmit={(verdict, reason, _pointer, details) => {
                    if (!decisionCurrent) return;
                    if (
                      verdict === "declined" &&
                      !taskDeclineDetails(
                        details,
                        pending.key,
                        new Set(tasks.map(({ key }) => key)),
                      )
                    ) {
                      setDecision({
                        ...decision,
                        error: `${details?.reasonText ?? "That key"} isn’t a task in this space.`,
                      });
                      return;
                    }
                    if (
                      commit(
                        decision.key,
                        verdict,
                        decision.version,
                        reason,
                        details,
                      )
                    )
                      setDecision(undefined);
                  }}
                  onCancel={() => {
                    setDecision(undefined);
                  }}
                />
              );
              return phone ? (
                <PhoneSheet
                  open
                  onOpenChange={(next) => {
                    if (!next) setDecision(undefined);
                  }}
                >
                  <PhoneSheetContent
                    className={reviewSheetCss.sheet}
                    variant="question"
                    size="tall"
                    context={`${pending.key} · ${pending.title}`}
                    title={`Review version ${String(decision.version)}`}
                  >
                    {body}
                  </PhoneSheetContent>
                </PhoneSheet>
              ) : (
                <Modal
                  phone={false}
                  scrollBody
                  title={`Review version ${String(decision.version)}`}
                  onClose={() => {
                    setDecision(undefined);
                  }}
                >
                  {body}
                </Modal>
              );
            })()}
        </div>
      )}
    </SampleAppFrame>
  );
  return (
    <SpaceStoryLinks navigate={routedFrame ? navigateStory : navigate}>
      {framed}
    </SpaceStoryLinks>
  );
}

export const TasksListStory = withStoryPins(TasksListScenario);
