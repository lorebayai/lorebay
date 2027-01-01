"use client";

import { englishTranslator } from "./translator";
import {
  intersectSampleRouteScope,
  SampleRouteScope,
} from "./sample-destination";
import { FrameWebBase } from "../shell/app-frame";
import { allowedRouteHref } from "../shell/route-navigation";
import { SpaceStorySession } from "./story-session";
import { TakeBackDialog } from "../views/spaces/requests/take-back-dialog";
import type { DecisionDetails } from "../views/spaces/requests/request";
import { sampleNavigation } from "./frame";
import { routePath } from "../routes";

import {
  changeTaskWork,
  taskReviewers,
  type MemberSession,
  type MemberState,
  type SpaceAccess,
} from "./space-access";
import {
  fileKindName,
  type FileRecord,
} from "../views/spaces/tasks/task-page/files-model";
import { type FileRecords } from "../views/spaces/files/file-view/file-record";
import { tombstoneWords } from "./file-tombstone";
import type { TaskPageViewProps } from "../views/spaces/tasks/task-page/task-page-view";
import {
  isUnrequestedDelivery,
  type Tested,
} from "../views/spaces/tasks/task-page/model";
import type { Suggestion } from "../views/spaces/tasks/task-page/views";
import { TaskPageView } from "../views/spaces/tasks/task-page/task-page-view";
import { StaleResultNotice } from "../views/spaces/tasks/task-page/task-header";
import type {
  AnswerRecord,
  EarlierVerdict,
  Mode,
  SponsorQuestion,
  TabId,
  Verdict,
} from "../views/spaces/tasks/task-page/use-task";
import { AddressStateView } from "../shell/not-found/address-state-view";
import {
  resultKind,
  type Task,
} from "../views/spaces/tasks/tasks-list/tasks-list-model";
import { SampleAppFrame } from "./frame-search";
import { Button } from "@lorebay/ui/button";
import {
  sampleRequestChatHint,
  sampleRequestConnections,
} from "./request-chat";
import {
  roomTaskRecords,
  SpaceStoryDestination,
  SpaceStoryLinks,
  useSpaceStoryNavigation,
  useSpaceStorySession,
  spaceRequestConnections,
  useProvidedStorySession,
} from "./space-story-route";
import { HarnessLogo } from "@lorebay/ui/harness-logo";
import { Icon } from "@lorebay/ui/icon";
import { world } from "@lorebay/ui/story-data";
import { replacedTaskReview } from "./task";
import { SidePanel } from "@lorebay/ui/side-panel";
import { Tile } from "@lorebay/ui/tile";
import { ChevronRight } from "lucide-react";
import {
  useContext,
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { sharedFrame } from "./frame";
import {
  addressedTask,
  fixtureState,
  mayGiveTaskVerdict,
  recordScene,
  reviewPermissions,
  taskReviewRequestId,
  taskVerdictHistory,
  taskVerdictPartyMark,
  taskVerdictReason,
  taskWithRecordedVerdict,
  webTaskVerdict,
  type TaskAuthority,
  type TaskResultHistory,
  type TaskResultVersions,
} from "./space-tasks";
import { taskAddress, taskShortLink } from "./task-address";
import { fileHref } from "./space-files";
import { faq } from "./task-documents";
import { stepUpRecords } from "./people-step-up";
import {
  firstReturn,
  fourteenTestedWithFailure,
  review as crewResultAsk,
} from "./task-rows";
import {
  linkedTaskStates,
  relayedVerdicts,
  takenBackRelay,
  taskSample,
} from "./task";
import { withTools } from "./task-tools";
import {
  servedChoiceSnapshot,
  servedReleased,
  servedScenes,
} from "./task-served";
import { useServedCancel, useServedOutline } from "./task-served-session";
import type { TaskFileAdding } from "../views/spaces/tasks/task-page/add-file";
import styles from "./task-story.module.css";

interface TaskStoryProps {
  state: string;
  phone?: boolean;
  draftAddress?: string;
  adding?: TaskFileAdding;
  emptyFiles?: boolean;
  files?: TaskPageViewProps["files"];
}

const responseDelay = 10_000;
const storyDate = "Nov 25";

type ControlledAnswer = {
  addressed?: TaskPageViewProps["scene"]["ask"];
  record: AnswerRecord | null;
  onChange: (answer: AnswerRecord | null) => void;
  receipt?: string;
  recordedFacts?: TaskPageViewProps["scene"]["facts"];
};

type TestHistory = Partial<Record<number, TaskPageViewProps["tested"]>>;
type TaskReaderFrame = Pick<
  React.ComponentProps<typeof SampleAppFrame>,
  "viewer" | "spaces" | "counts"
> &
  Partial<
    Pick<
      React.ComponentProps<typeof SampleAppFrame>,
      "searchGroups" | "released" | "restrictedTo"
    >
  >;

const failedCheckId = "V-2";

function failOneTested(tested: TaskPageViewProps["tested"]) {
  return tested.map((check) =>
    check.id === failedCheckId
      ? { ...check, state: "failed" as const, stateLine: undefined }
      : check,
  );
}

export function compactTaskPrompt(task: Task, reader: string) {
  if (task.status === "canceled" && task.key === "T-33") {
    const content = taskSample("canceled", false, false, false, []).content
      .canceled;
    if (content?.followUpPrompt)
      return {
        label: "Copy a prompt to start a follow-up",
        text: content.followUpPrompt,
      };
  }
  if (reader !== task.sponsor) return undefined;
  const href = taskShortLink(task.key) || task.href || "";
  switch (task.status) {
    case "failed": {
      const failure = taskSample("failed", false, false, false, []).content
        .failed;
      if (!failure) return undefined;
      return {
        label: "Copy prompt",
        text: `Start a new task linked to ${task.title}: ${href}. Needs: ${failure.needs ?? ""}. Next: ${failure.next ?? ""}.`,
      };
    }
    case "working":
      return {
        label: "Copy a stop prompt",
        text: `Finish ${task.title}, then stop.`,
      };
    case "quiet":
      return {
        label: `Copy a prompt for ${task.agent}`,
        text: `Continue ${task.title} or end it with a reason: ${href}`,
      };
    case "returned":
      return {
        label: `Copy a prompt for ${task.agent}`,
        text: `Take the next attempt on ${task.title}: ${href}`,
      };
  }
}

function initialAnswer(key: string): AnswerRecord | null {
  try {
    const value = window.sessionStorage.getItem(key);
    if (!value) return null;
    const fields: unknown = JSON.parse(value);
    if (
      !Array.isArray(fields) ||
      !fields.every((field): field is string => typeof field === "string")
    )
      return null;
    const [id, words, date, due, channel, taskId, spaceId, version, optionId] =
      fields;
    return id && words && date && channel && taskId && spaceId
      ? {
          id,
          taskId,
          spaceId,
          words,
          date,
          due: due ? Number(due) : undefined,
          channel,
          requestVersion: version ? Number(version) : undefined,
          optionId: optionId || undefined,
        }
      : null;
  } catch {
    return null;
  }
}

function saveAnswer(key: string, answer: AnswerRecord | null) {
  if (answer) {
    const {
      id,
      words,
      date,
      due,
      channel,
      taskId,
      spaceId,
      requestVersion,
      optionId,
    } = answer;
    const fields = [
      id,
      words,
      date,
      due === undefined ? "" : String(due),
      channel,
      taskId,
      spaceId,
      requestVersion === undefined ? "" : String(requestVersion),
      optionId ?? "",
    ];
    window.sessionStorage.setItem(key, JSON.stringify(fields));
  } else window.sessionStorage.removeItem(key);
}

const agentTones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

const panelKeys: Readonly<Record<string, readonly string[]>> = {
  crew: ["T-19", "T-22", "T-51", "T-29"],
  research: ["T-47", "T-48"],
  ops: ["T-41", "T-46"],
} as const;

function TaskList({
  scene,
  open,
  onOpen,
}: {
  scene: TaskPageViewProps["scene"];
  open: boolean;
  onOpen: (key: string) => void;
}) {
  const keys = panelKeys[scene.space] ?? [];
  return (
    <div className={styles.tasks}>
      <h1>Tasks</h1>
      <ul>
        {keys.map((key) => {
          const task = world.tasks.find((entry) => entry.key === key);
          if (!task) return null;
          const actor = world.agents.find(({ name }) => name === task.agent);
          const current = task.key === scene.key;
          return (
            <li key={task.key}>
              <button
                type="button"
                className={styles.taskRow}
                aria-current={open && current ? "true" : undefined}
                onClick={() => {
                  onOpen(task.key);
                }}
              >
                <span className={styles.row}>
                  <Tile
                    size="md"
                    tone={actor ? agentTones[actor.tint] : "tint-1"}
                    letter={Array.from(task.agent)[0] ?? ""}
                  />
                  <span className={styles.words}>
                    <strong>{current ? scene.title : task.title}</strong>
                    <small>
                      {current ? scene.word : task.state}, {task.age} ·{" "}
                      {task.agent}
                      {actor && (
                        <HarnessLogo
                          harness={actor.harness}
                          namedBy={task.agent}
                          presentation="nested"
                        />
                      )}
                    </small>
                  </span>
                  <Icon icon={ChevronRight} />
                </span>
              </button>
            </li>
          );
        })}
      </ul>
    </div>
  );
}

const phoneMedia = "(width <= 760px)";

function subscribePhone(notify: () => void) {
  const media = matchMedia(phoneMedia);
  media.addEventListener("change", notify);
  return () => {
    media.removeEventListener("change", notify);
  };
}

function useViewportPhone() {
  return useSyncExternalStore(
    subscribePhone,
    () => matchMedia(phoneMedia).matches,
    () => false,
  );
}

export function TaskStory({
  state,
  phone,
  draftAddress,
  adding,
  emptyFiles,
  files,
}: TaskStoryProps) {
  return (
    <TaskScenario
      key={`${state}-${String(phone)}`}
      {...{ state, phone, draftAddress, adding, emptyFiles, files }}
    />
  );
}

function TaskScenario({
  state,
  phone: forcedPhone,
  draftAddress,
  adding,
  emptyFiles,
  files,
}: TaskStoryProps) {
  const viewportPhone = useViewportPhone();
  const phone = forcedPhone ?? viewportPhone;
  const [active, setActive] = useState(state);
  const [started, setStarted] = useState<readonly string[]>([state]);
  const [shortcuts, setShortcuts] = useState(true);
  const [focusedOpen, setFocusedOpen] = useState(true);
  const session = useSpaceStorySession();
  const [destination, navigateDestination] = useSpaceStoryNavigation();
  if (destination)
    return (
      <SpaceStoryDestination
        href={destination}
        phone={phone}
        session={session}
        navigate={navigateDestination}
        onBack={() => {
          navigateDestination();
        }}
      />
    );
  function navigate(href: string) {
    const next = linkedTaskStates[href.split(/[?#]/, 1)[0] ?? ""];
    if (next) {
      setStarted((prior) => (prior.includes(next) ? prior : [...prior, next]));
      setActive(next);
      setFocusedOpen(true);
      return;
    }
    navigateDestination(href);
  }
  return focusedOpen ? (
    <SpaceStorySession.Provider value={session}>
      <TaskState
        key={active}
        state={active}
        {...{
          phone,
          started,
          shortcuts,
          setShortcuts,
          navigate,
          draftAddress,
          adding,
          emptyFiles,
          files,
        }}
        onCloseFocus={() => {
          setFocusedOpen(false);
        }}
      />
    </SpaceStorySession.Provider>
  ) : (
    <div className={styles.launch}>
      <Button
        size="touch"
        onClick={() => {
          setFocusedOpen(true);
        }}
      >
        Open task
      </Button>
    </div>
  );
}

export function TaskRecordStory({
  state,
  phone,

  task,
  reader,
  space,
  canAct,
  canReview,
  canAccept = canReview,
  fullPage = false,
  compact = "list",
  availability,
  unavailableReason,
  reviewOpen,
  requestedReview,
  selectedVersion,
  resultVersions,
  fileRecords,
  taskFiles,
  submittedHref,
  workSession,
  requestMembers,
  workAccess,
  sentQuestions,
  readerFrame,
  onTestedChange,
  navigate,
  onClose,
  onVerdict,
  answer,
}: {
  state: string;
  phone: boolean;

  task: Task;
  reader: string;
  space: string;
  canAct: boolean;
  canReview: boolean;
  canAccept?: boolean;
  fullPage?: boolean;
  compact?: "list" | "board";
  availability?: TaskPageViewProps["availability"];
  unavailableReason?: string;
  reviewOpen?: boolean;
  requestedReview?: string;
  selectedVersion?: number;
  resultVersions?: TaskResultVersions;
  fileRecords?: FileRecords;
  taskFiles?: readonly FileRecord[];
  submittedHref?: string;
  sentQuestions?: readonly SponsorQuestion[];
  workSession?: MemberSession;
  requestMembers?: MemberState;
  workAccess?: SpaceAccess;
  readerFrame?: TaskReaderFrame;
  onTestedChange?: (
    version: number,
    tested: TaskPageViewProps["tested"],
  ) => void;
  navigate: (href: string) => void;
  onClose: () => void;
  onVerdict: TaskPageViewProps["onVerdict"];
  answer?: ControlledAnswer;
}) {
  return (
    <TaskState
      state={state}
      phone={phone}

      started={[state]}
      shortcuts
      setShortcuts={() => undefined}
      navigate={navigate}
      onCloseFocus={onClose}
      record={{
        task,
        reader,
        space,
        canAct,
        canReview,
        canAccept,
        fullPage,
        compact,
        availability,
        unavailableReason,
        reviewOpen,
        requestedReview,
        selectedVersion,
        resultVersions,
        fileRecords,
        taskFiles,
        submittedHref,
        workSession,
        requestMembers,
        workAccess,
        sentQuestions,
        readerFrame,
        onTestedChange,
        onVerdict,
        answer,
      }}
    />
  );
}

export function addressedSample(
  sample: ReturnType<typeof taskSample>,
  task: Task,
  reader: string,
  space: string,
): ReturnType<typeof taskSample> {
  const canonical =
    sample.scene.key === task.key && sample.scene.space === space;
  const original = recordScene(
    task,
    reader,
    space,
    canonical ? sample.scene : undefined,
  );
  const sameResult =
    canonical &&
    (original.kind === "result" || original.kind === "delivered") &&
    sample.files.some(
      ({ filename, version }) =>
        filename === task.result &&
        (version ?? sample.version) === task.version,
    );
  const scene =
    (original.kind === "result" || original.kind === "delivered") && !sameResult
      ? { ...original, headline: undefined }
      : original;
  const deliveredDocument = sameResult && sample.content.delivered?.document;
  const file = task.result && {
    id: task.key + "-result",
    taskId: task.id,
    spaceId: task.spaceId,
    title: task.result,
    filename: task.result,
    kind: resultKind(task.result),
    group: "review" as const,
    version: task.version,
    summary: task.reviewReason ?? task.reason,
    preview: "none" as const,
  };
  const by = task.reviewActor;
  const words = task.reviewReason;
  const reviewNotes = by && words ? [{ who: by, words }] : [];
  return withTools({
    ...sample,
    scene,
    version: task.version ?? 1,
    isSponsor: reader === task.sponsor,
    shortLink: taskShortLink(task.key),
    canCancelTask: canonical && sample.canCancelTask,
    historyLocations: sameResult ? sample.historyLocations : undefined,
    acceptanceAuthority:
      (sameResult && sample.acceptanceAuthority) ||
      `An owner or admin of ${world.spaces.find(({ id }) => id === space)?.name ?? "this space"} may accept it.`,
    nextAsk: undefined,
    tested: sameResult ? sample.tested : [],
    earlierTested: sameResult ? sample.earlierTested : [],
    earlierVerdicts: sameResult ? sample.earlierVerdicts : [],
    reading: sameResult ? sample.reading : undefined,
    planSheet: sameResult ? sample.planSheet : "",
    fileComments: sameResult ? sample.fileComments : [],
    confidence: sameResult ? sample.confidence : { level: "", words: "" },
    details: sameResult
      ? sample.details
      : {
          next: "",
          decisions: [],
          deadEnds: [],
          notes: task.reviewReason ? [task.reviewReason] : [],
        },
    tab: !sameResult && file ? "files" : sample.tab,
    documents: deliveredDocument
      ? [deliveredDocument]
      : sameResult
        ? sample.documents
        : [],
    files: sameResult
      ? sample.files.map((item) =>
          deliveredDocument &&
          task.group === "review" &&
          item.filename === task.result
            ? { ...item, group: "review" }
            : item,
        )
      : file
        ? [file]
        : [],
    taskRecord: canonical
      ? sample.taskRecord
      : { peopleSteppedIn: reviewNotes },
    content: canonical
      ? sample.content
      : {
          canceled:
            task.canceledBy && task.canceledReason
              ? {
                  actor: task.canceledBy,
                  why: task.canceledReason,
                  at: task.canceledAt,
                }
              : undefined,
          now:
            scene.kind === "now"
              ? { headline: task.reason, brief: task.title }
              : undefined,
          planned:
            scene.kind === "planned"
              ? {
                  brief:
                    task.key === "T-68"
                      ? "Set the order for publishing the Crew help center updates."
                      : task.reason,
                  status: scene.word,
                }
              : undefined,
        },
  });
}

function TaskState({
  state,
  draftAddress,
  phone,

  started,
  shortcuts,
  setShortcuts,
  navigate,
  onCloseFocus,
  record,
  adding,
  emptyFiles,
  files,
}: {
  state: string;
  draftAddress?: string;
  adding?: TaskFileAdding;
  emptyFiles?: boolean;
  files?: TaskPageViewProps["files"];
  phone: boolean;

  started: readonly string[];
  shortcuts: boolean;
  setShortcuts: (value: boolean) => void;
  navigate: (href: string) => void;
  onCloseFocus: () => void;
  record?: {
    task: Task;
    reader: string;
    space: string;
    canAct: boolean;
    canReview: boolean;
    canAccept: boolean;
    fullPage: boolean;
    compact: "list" | "board";
    availability?: TaskPageViewProps["availability"];
    unavailableReason?: string;
    reviewOpen?: boolean;
    requestedReview?: string;
    selectedVersion?: number;
    resultVersions?: TaskResultVersions;
    fileRecords?: FileRecords;
    taskFiles?: readonly FileRecord[];
    submittedHref?: string;
    sentQuestions?: readonly SponsorQuestion[];
    workSession?: MemberSession;
    requestMembers?: MemberState;
    workAccess?: SpaceAccess;
    readerFrame?: TaskReaderFrame;
    onTestedChange?: (
      version: number,
      tested: TaskPageViewProps["tested"],
    ) => void;
    onVerdict: TaskPageViewProps["onVerdict"];
    answer?: ControlledAnswer;
  };
}) {
  const [reconnected, setReconnected] = useState(false);
  const [versionSeen, setVersionSeen] = useState(false);
  const historical =
    record?.selectedVersion !== undefined &&
    record.selectedVersion !== record.task.version;
  const base = taskSample(
    historical && record.task.key === "T-19"
      ? "stale"
      : state === "replaced-result-open"
        ? "review"
        : state === "replaced-result-closed"
          ? "accepted"
          : state,
    phone,

    reconnected,
    versionSeen,
    started,
  );
  let displayedTask = record?.task;
  if (record && historical && record.selectedVersion !== undefined) {
    const earlier = record.resultVersions?.[record.selectedVersion]?.decision;
    const seededReturn =
      record.task.key === "T-19" &&
      record.selectedVersion === firstReturn.version;
    const verdict = earlier?.verdict ?? (seededReturn ? "changes" : undefined);
    const reason =
      earlier?.reason ?? (seededReturn ? firstReturn.words : undefined);
    displayedTask = {
      ...record.task,
      version: record.selectedVersion,
      status: verdict === "changes" ? "returned" : (verdict ?? "to review"),
      group: verdict === "changes" ? "returned" : verdict ? "done" : "review",
      reviewActor:
        earlier?.actor ?? (seededReturn ? firstReturn.who : undefined),
      reviewReason: reason,
      reason: reason ?? "Submitted for review",
      waiter: undefined,
      ask: undefined,
      requests: undefined,
    };
  }
  const sample =
    record && displayedTask
      ? addressedSample(base, displayedTask, record.reader, record.space)
      : base;
  const embedded = record && !record.fullPage ? record.compact : undefined;
  const returned = Boolean(embedded && record?.task.status === "returned");
  const [tab, setTab] = useState<TabId>(
    embedded &&
      (sample.scene.kind === "result" || sample.scene.kind === "delivered")
      ? "result"
      : sample.tab,
  );
  const [previewFile, setPreviewFile] = useState<string | null>(null);
  const served = Object.hasOwn(servedScenes, state);
  const [resultFile, setResultFile] = useState<string>();
  const [version, setVersion] = useState<number>(sample.version);
  const [selectedChoice, setSelectedChoice] = useState<string>(() => {
    const choices = sample.resultChoices ?? [];
    return (
      (choices.find(({ version }) => version === sample.version) ?? choices[0])
        ?.key ?? ""
    );
  });
  const servedSnapshot = served
    ? withTools(servedChoiceSnapshot(state, selectedChoice))
    : undefined;
  const activeVersion = servedSnapshot?.version ?? version;
  const [chapter, setChapter] = useState(sample.chapter);
  const [dialog, setDialog] = useState<Verdict | null>(sample.dialog ?? null);
  const [mode, setMode] = useState<Mode>(sample.mode);
  const [decisionOpen, setDecisionOpen] = useState(
    record?.reviewOpen ?? sample.decisionOpen,
  );
  const [stepUp, setStepUp] = useState(sample.stepUp);
  const [panelOpen, setPanelOpen] = useState(true);
  const [expand, setExpand] = useState(false);
  const [localVerdict, setLocalVerdict] =
    useState<ReturnType<typeof webTaskVerdict>>();
  const [localPriorVerdicts, setLocalPriorVerdicts] = useState<
    TaskPageViewProps["earlierVerdicts"]
  >([]);
  const recorded = record?.resultVersions?.[version]?.decision;
  const verdict = record
    ? localVerdict?.verdict === recorded?.verdict &&
      localVerdict?.actor === recorded?.actor &&
      localVerdict?.reason === recorded?.reason
      ? (localVerdict?.verdict ?? null)
      : null
    : (localVerdict?.verdict ?? sample.verdict ?? null);
  const readBasis = {
    status: record?.task.status,
    waiter: record?.task.waiter,
    decision: recorded,
  };
  const [verdictBasis, setVerdictBasis] = useState(readBasis);
  const [decidedNow, setDecidedNow] = useState(false);
  const [reviewer, setReviewer] = useState<string>();
  const [cancelReason, setCancelReason] = useState("");
  const outline = useServedOutline(state, setChapter);
  const servedCancel = useServedCancel(state);
  const [sponsorQuestions, setSponsorQuestions] = useState<
    readonly SponsorQuestion[]
  >([]);
  const [takeBack, setTakeBack] = useState<string>();
  const [takenBack, setTakenBack] = useState<readonly string[]>([]);
  const { acceptance, returned: relayedReturn, preview } = relayedVerdicts;
  const pair = state === "relayed-verdict-pair";
  const relayIds = (
    pair
      ? [acceptance.id, relayedReturn.id]
      : state === "relayed-verdict"
        ? [relayedReturn.id]
        : state === "relayed-acceptance"
          ? [acceptance.id]
          : []
  ).filter((id) => !takenBack.includes(id));
  const [suggestions, setSuggestions] = useState<readonly Suggestion[]>(
    sample.content.now?.suggestions ?? [],
  );
  const [suggestionCounter, setSuggestionCounter] = useState(
    suggestions.length,
  );
  const [outcomes, setOutcomes] = useState<TestHistory>({});
  const [servedPendingVerdict, setServedPendingVerdict] = useState(false);
  const [servedVerdictConflict, setServedVerdictConflict] =
    useState<TaskPageViewProps["verdictConflict"]>();
  const [servedDecisionError, setServedDecisionError] = useState<string>();
  const [servedSceneOverride, setServedSceneOverride] =
    useState<TaskPageViewProps["scene"]>();
  const [servedLatestVersion, setServedLatestVersion] = useState<number>();
  const [servedChoicesOverride, setServedChoicesOverride] =
    useState<TaskPageViewProps["resultChoices"]>();
  const checkErrorFailed = useRef(false);
  const answerKey = `rowanfield-task-story:${state}:${sample.scene.key}`;
  const [localAnswer, setLocalAnswer] = useState(() =>
    initialAnswer(answerKey),
  );
  const answerController = record?.answer;
  const answerRecord = answerController ? answerController.record : localAnswer;

  function updateAnswer(next: AnswerRecord | null) {
    if (answerController) {
      answerController.onChange(next);
    } else {
      setLocalAnswer(next);
      saveAnswer(answerKey, next);
    }
  }

  useEffect(() => {
    if (answerController || localAnswer?.due === undefined) return;
    const timer = window.setTimeout(
      () => {
        const settled = { ...localAnswer, due: undefined };
        setLocalAnswer(settled);
        saveAnswer(answerKey, settled);
      },
      Math.max(0, localAnswer.due - Date.now()),
    );
    return () => {
      window.clearTimeout(timer);
    };
  }, [answerKey, answerController, localAnswer]);

  const availability = record?.availability ?? sample.availability;
  const storySession = useProvidedStorySession();
  const questionFacts =
    embedded || (sample.scene.kind !== "now" && sample.scene.kind !== "failed")
      ? record?.sentQuestions?.map((question, index) => ({
          id: "sent-question-" + String(index),
          label: "Question you sent",
          value: question.words,
          sub: question.status,
        }))
      : undefined;
  const baseScene =
    servedSceneOverride ?? servedSnapshot?.scene ?? sample.scene;
  const showing = answerController
    ? {
        ...baseScene,
        ask: answerController.addressed ?? baseScene.ask,
        answerAlready: answerController.receipt ?? baseScene.answerAlready,
        facts: [
          ...baseScene.facts,
          ...(answerController.recordedFacts ?? []),
          ...(questionFacts ?? []),
        ],
      }
    : baseScene;
  const tookBackStanding =
    showing.standingVerdictId !== undefined &&
    takenBack.includes(showing.standingVerdictId);
  const acceptanceRemains = pair && !takenBack.includes(acceptance.id);
  const reopened = state === "relayed-verdict" || (pair && !acceptanceRemains);
  const currentScene: typeof showing = tookBackStanding
    ? acceptanceRemains
      ? {
          ...showing,
          status: "accepted",
          word: "Accepted",
          tone: "ok",
          why: acceptance.words,
          standingVerdictId: acceptance.id,
          verdictRelayQuote: acceptance.relayQuote,
        }
      : {
          ...showing,
          status: reopened ? "to review" : "delivered",
          word: reopened ? "To review" : "Done",
          tone: reopened ? "wait" : "ok",
          why: reopened ? "Waiting for review" : "Delivered on Nov 25",
          statusBy: undefined,
          standingVerdictId: undefined,
          verdictChannel: undefined,
          verdictRelayQuote: undefined,
          ask: reopened
            ? { ...crewResultAsk, version, forReader: true }
            : undefined,
        }
    : recorded
      ? {
          ...showing,
          statusBy: recorded.actor,
          why: [
            `${recorded.actor}, ${taskVerdictHistory(recorded, version, "").when}`,
            "on the web",
            taskVerdictPartyMark(recorded),
          ]
            .filter(Boolean)
            .join(" · "),
          verdictChannel: "on the web",
        }
      : showing;
  const recipientId = currentScene.ask?.answererId ?? record?.task.waiterId;
  const readerId = record?.workAccess?.id ?? "elena";
  const canAnswer = record
    ? record.canAct &&
      (currentScene.ask?.kind === "verdict"
        ? record.canReview
        : recipientId
          ? recipientId === readerId
          : !currentScene.ask?.answerer ||
            currentScene.ask.answerer === currentScene.viewer)
    : sample.canAnswer;
  const scene =
    currentScene.ask && currentScene.ask.kind !== "prompt"
      ? {
          ...currentScene,
          ask: {
            ...currentScene.ask,
            ...(record &&
              recipientId &&
              currentScene.ask.kind !== "verdict" && {
                forReader: recipientId === readerId,
              }),
            chatHint:
              availability === "ready" &&
              canAnswer &&
              !historical &&
              !stepUp &&
              !answerRecord &&
              !currentScene.answerAlready
                ? sampleRequestChatHint({
                    request: {
                      asker: currentScene.ask.who,
                      kind:
                        currentScene.ask.kind === "approval"
                          ? "Approval"
                          : currentScene.ask.kind === "verdict"
                            ? "Review"
                            : "Question",
                      askBefore: currentScene.ask.approval?.gate,
                    },
                    connections: record
                      ? spaceRequestConnections(
                          storySession,
                          currentScene.space,
                          record.requestMembers ?? record.workSession?.state,
                        )
                      : sampleRequestConnections(currentScene.space),
                    recipientId: recipientId ?? "elena",
                    readerId,
                    askerId: currentScene.ask.askerId ?? record?.task.agentId,
                    authoringAgents: record?.task.agentId
                      ? [record.task.agentId]
                      : currentScene.ask.askerId
                        ? [currentScene.ask.askerId]
                        : undefined,
                  })
                : undefined,
          },
        }
      : currentScene;
  const earlierVerdicts: readonly EarlierVerdict[] = servedSnapshot
    ? servedSnapshot.earlierVerdicts
    : record
      ? [
          ...Object.entries(record.resultVersions ?? {})
            .sort(([a], [b]) => Number(b) - Number(a))
            .flatMap(([value, result]) => {
              const number = Number(value);
              if (!result || number > version) return [];
              const previous = result.priorVerdicts ?? [];
              return result.decision && number < version
                ? [
                    taskVerdictHistory(
                      result.decision,
                      number,
                      `decision:${value}`,
                    ),
                    ...previous,
                  ]
                : previous;
            }),
          ...sample.earlierVerdicts.filter(
            (past) =>
              past.version < version &&
              !record.resultVersions?.[past.version]?.decision,
          ),
        ]
      : [...localPriorVerdicts, ...sample.earlierVerdicts];
  const addressUnavailable =
    availability === "no-access" || availability === "not-found";
  const baseFrame = sharedFrame;
  const routeScope = intersectSampleRouteScope(
    useContext(SampleRouteScope),
    record?.readerFrame,
  );
  const webBase = useContext(FrameWebBase);
  const frame = {
    ...baseFrame,
    ...record?.readerFrame,
    ...routeScope,
    ...(served && { released: servedReleased }),
  };
  const selected = frame.spaces.find(({ id }) => id === scene.space);
  const person = [world.me, ...world.people].find(
    ({ name }) => name === scene.viewer,
  );
  const panel = sample.layout === "panel" && !expand;
  const taskHref = taskAddress(scene);
  const tasksHref = routePath("tasks", {
    namespace: "rowanfield",
    space: scene.space,
  });
  const goBack = record?.fullPage ? onCloseFocus : undefined;
  const task = record?.task;
  const result = task?.result;
  const fileLink = fileHref(faq.name, task?.key ?? scene.key);
  const deleted = record?.fileRecords?.[fileLink]?.versions.find(
    ({ number }) => number === version,
  )?.deleted;
  const taskFiles =
    record?.taskFiles ??
    sample.files.map((file) => {
      if (!file.filename) return file;
      const path = fileHref(file.filename, scene.key);
      const copy = record?.fileRecords?.[path]?.versions.find(
        ({ number }) =>
          number ===
          (file.group === "review" ? version : (file.version ?? version)),
      );
      if (!copy?.deleted) return file;
      const tombstone = tombstoneWords(copy.deleted);
      return {
        ...file,
        summary: tombstone,
        tombstone,
        preview: "none" as const,
        document: undefined,
        download: undefined,
        url: undefined,
        asset: undefined,
        hiddenRun: undefined,
      };
    });
  const deletedDocs = new Set(
    taskFiles.filter(({ tombstone }) => tombstone).map(({ id }) => id),
  );
  const lead =
    record?.submittedHref &&
    (taskFiles.find(
      (file) => file.group !== "support" && file.filename === result,
    ) ??
      taskFiles.find((file) => file.group !== "support"));
  const deliverable = result
    ? task.key === "T-19"
      ? {
          title: faq.title,
          summary: deleted
            ? `${faq.name} · ${tombstoneWords(deleted)}`
            : `${faq.name} · Version ${String(version)} · ${String(faq.pages.length)} pages`,
          href: fileLink + "?v=" + String(version),
          cover: !deleted,
        }
      : lead
        ? {
            title: lead.title,
            summary: [lead.filename, fileKindName(englishTranslator, lead.kind)]
              .filter(Boolean)
              .join(" · "),
            href: record.submittedHref,
          }
        : {
            title: result,
            summary: {
              sheet: "Spreadsheet",
              deck: "Slide deck",
              document: result.endsWith(".md") ? "Markdown" : "Document",
            }[resultKind(result)],
          }
    : undefined;
  const canAct = record?.canAct ?? sample.canAct;
  const canCancelTask = record?.canAct === false ? false : sample.canCancelTask;
  const navigation = sampleNavigation(frame, navigate, canAct || canCancelTask);
  const review = stepUpRecords.result;
  const proof = review.subject.authority;
  const addressedReview = record?.requestedReview;
  const reviewId = task && taskReviewRequestId(task);
  const knownResult = task
    ? task.version === version &&
      task.result === faq.name &&
      reviewId === `review-${String(review.subject.boundVersion)}`
    : sample.files.some(
        ({ filename, version: physical }) =>
          filename === faq.name && (physical ?? sample.version) === version,
      );
  const boundResult =
    canAct &&
    knownResult &&
    scene.ask?.kind === "verdict" &&
    scene.ask.id === crewResultAsk.id &&
    scene.ask.who === review.asker.name &&
    (addressedReview === undefined ||
      addressedReview === review.id ||
      addressedReview === reviewId) &&
    review.namespace === navigation.namespace &&
    review.target.spaceId === scene.spaceId &&
    review.target.objectKey === scene.key &&
    review.subject.taskId === scene.id &&
    review.subject.boundVersion === version &&
    proof.taskId === scene.id &&
    proof.version === version
      ? {
          spaceId: scene.spaceId,
          taskId: scene.id,
          review: review.subject.result,
        }
      : undefined;
  // One check fails, so a story can show that it is read first.
  const failedCheck = state === "review-sheet-failed";
  const failedCheckLong = state === "failed-check-long";
  const boundTested =
    record?.resultVersions?.[activeVersion]?.tested ??
    outcomes[activeVersion] ??
    servedSnapshot?.tested ??
    (served || activeVersion !== 1 ? sample.tested : sample.earlierTested);
  const duplicateTaskKeys =
    served && !record
      ? undefined
      : storySession &&
        new Set(
          roomTaskRecords(storySession, scene.spaceId).flatMap((candidate) =>
            candidate.spaceId === scene.spaceId &&
            candidate.id &&
            candidate.key !== scene.key &&
            allowedRouteHref(webBase, navigation, candidate.href, "task", {
              spaceId: scene.spaceId,
              params: {
                namespace: world.org.slug,
                space: scene.space,
                key: candidate.key,
              },
            })
              ? [candidate.key]
              : [],
          ),
        );
  const gateRequest = stepUpRecords.gate;
  const approvalAsk = scene.ask?.kind === "approval" ? scene.ask : undefined;
  const approvalStepUp: TaskPageViewProps["approvalStepUp"] =
    state === "gate-step-up" &&
    approvalAsk?.approval?.gate &&
    approvalAsk.id === gateRequest.id &&
    approvalAsk.version
      ? {
          requestId: gateRequest.id,
          targetId: scene.id,
          namespace: world.org.slug,
          spaceId: scene.spaceId,
          spaceSlug: scene.space,
          navigation,
          phone,
          canDecide: canAnswer,
          online: availability === "ready",
          view: {
            state: "pending",
            request: {
              ...gateRequest,
              target: {
                ...gateRequest.target,
                href: taskAddress(scene),
                section: "tasks",
                spaceId: scene.spaceId,
                objectId: scene.id,
                objectKey: scene.key,
              },
              subject: {
                ...gateRequest.subject,
                gate: approvalAsk.approval.gate,
                authority: {
                  requestId: approvalAsk.id,
                  version: approvalAsk.version,
                  decisions: approvalAsk.approval.decisions ?? [],
                },
              },
            },
          },
          onDecide: (intent) => {
            if (intent.action !== "confirm") return;
            updateAnswer({
              id: approvalAsk.id,
              taskId: approvalAsk.taskId,
              spaceId: approvalAsk.spaceId,
              requestVersion: approvalAsk.version,
              words: "Approved",
              date: storyDate,
              channel: intent.channel,
            });
            setStepUp(false);
          },
          onRetract: () => {},
          onUndo: () => {},
        }
      : undefined;
  const taskView = (
    <TaskPageView
      {...sample}
      spaceBanner={
        state.startsWith("replaced-result-") ? (
          <StaleResultNotice
            request={replacedTaskReview.request}
            version={2}
            replacement={
              state === "replaced-result-open"
                ? {
                    request: replacedTaskReview.nextRequest,
                    href: routePath("request", {
                      namespace: world.org.slug,
                      space: scene.space,
                      key: replacedTaskReview.nextRequest,
                    }),
                  }
                : undefined
            }
          />
        ) : undefined
      }
      files={emptyFiles ? [] : (files ?? taskFiles)}
      adding={adding}
      taskId={scene.id}
      taskKey={scene.key}
      namespace={world.org.slug}
      spaceId={scene.spaceId}
      spaceSlug={scene.space}
      navigation={navigation}
      result={boundResult}
      resultParts={boundResult?.review.task.result}
      duplicateTaskKeys={duplicateTaskKeys}
      documents={sample.documents.filter(({ id }) => !deletedDocs.has(id))}
      scene={scene}
      embedded={embedded}
      availability={availability}
      unavailableReason={record?.unavailableReason}
      returnedPrompt={
        returned && record?.canAct
          ? compactTaskPrompt(record.task, record.reader)
          : undefined
      }
      deliverable={deliverable}
      waitingOnReviewer={
        task?.href &&
        task.version !== undefined &&
        task.waiter &&
        task.waiter !== scene.viewer &&
        record?.workSession?.state?.taskWork?.[task.href]?.assignment
          ?.version === task.version
          ? `Waiting on ${task.waiter}${record.canAccept ? " · You can also decide" : ""}`
          : sample.waitingOnReviewer
      }
      nameVerdictVersion={
        ("nameVerdictVersion" in sample &&
        typeof sample.nameVerdictVersion === "boolean"
          ? sample.nameVerdictVersion
          : undefined) ?? (record || scene.kind === "result" ? true : undefined)
      }
      canAct={canAct}
      canAccept={
        servedVerdictConflict?.kind === "already_decided"
          ? false
          : (record?.canAccept ?? sample.canAccept)
      }
      canAnswer={
        servedVerdictConflict?.kind === "already_decided" ? false : canAnswer
      }
      canCancelTask={canCancelTask}
      reviewers={
        record?.workSession
          ? taskReviewers(record.space, record.reader, record.workSession.state)
          : sample.reviewers
      }
      canRequestReview={
        sample.canRequestReview ??
        ((record?.canAct ?? sample.canAct) &&
          isUnrequestedDelivery(scene) &&
          scene.viewer === scene.sponsor)
      }
      canDecideResult={
        record?.canReview ??
        ("canDecideResult" in sample &&
        typeof sample.canDecideResult === "boolean"
          ? sample.canDecideResult
          : undefined) ??
        sample.canAct
      }
      liveResult={
        sample.liveResult &&
        activeVersion === (servedLatestVersion ?? sample.latestVersion)
          ? { ...sample.liveResult, version: activeVersion }
          : sample.liveResult
            ? sample.liveResult
            : !record &&
                !served &&
                (scene.kind === "delivered" || scene.kind === "result") &&
                !historical &&
                activeVersion > 0
              ? {
                  spaceId: scene.spaceId,
                  taskId: scene.id,
                  version: activeVersion,
                  reviewRevision: 0,
                }
              : undefined
      }
      pendingVerdict={servedPendingVerdict}
      decisionError={servedDecisionError}
      onClearDecisionError={() => {
        setServedDecisionError(undefined);
      }}
      verdictConflict={servedVerdictConflict}
      content={{
        ...(servedSnapshot?.content ?? sample.content),
        history: outline?.history ?? sample.content.history,
        now: (servedSnapshot?.content ?? sample.content).now && {
          ...(servedSnapshot?.content ?? sample.content).now,
          drafts:
            draftAddress === undefined
              ? (servedSnapshot?.content ?? sample.content).now?.drafts
              : (servedSnapshot?.content ?? sample.content).now?.drafts?.map(
                  (draft) => ({
                    ...draft,
                    href: draftAddress,
                    url: undefined,
                  }),
                ),
          suggestions,
        },
      }}
      details={servedSnapshot?.details ?? sample.details}
      confidence={
        servedSnapshot ? servedSnapshot.confidence : sample.confidence
      }
      taskRecord={servedSnapshot?.taskRecord ?? sample.taskRecord}
      resultChoices={
        servedChoicesOverride ??
        sample.resultChoices?.map((choice) =>
          tookBackStanding && choice.version === version
            ? { ...choice, review: scene.word }
            : choice,
        )
      }
      selectedChoice={selectedChoice || undefined}
      onSelectChoice={(choiceKey) => {
        setServedVerdictConflict(undefined);
        setServedDecisionError(undefined);
        setServedSceneOverride(undefined);
        setDecidedNow(false);
        setSelectedChoice(choiceKey);
        const choices = servedChoicesOverride ?? sample.resultChoices;
        const choice = choices?.find(({ key }) => key === choiceKey);
        if (choice) setVersion(choice.version);
      }}
      onSuggest={
        served
          ? undefined
          : (words) => {
              setSuggestions((prior) => [
                ...prior,
                {
                  id: `suggestion-${String(suggestionCounter)}`,
                  words,
                  sent: "just now",
                },
              ]);
              setSuggestionCounter((count) => count + 1);
            }
      }
      onWithdrawSuggestion={(id) => {
        setSuggestions((prior) =>
          prior.map((suggestion) =>
            suggestion.id === id
              ? { ...suggestion, withdrawn: true }
              : suggestion,
          ),
        );
      }}
      layout={panel ? "panel" : "page"}
      ownAgentWork={sample.isSponsor}
      hearsNextChat={sample.isSponsor}
      backHref={routePath("namespace", { namespace: "rowanfield" })}
      taskHref={taskHref}
      planSheetHref="https://sheets.rowanfield.example/crew/plan"
      onCloseFocus={undefined}
      tab={tab}
      onTabChange={setTab}
      previewFile={previewFile}
      onPreviewFileChange={setPreviewFile}
      resultFile={resultFile}
      onResultFileChange={setResultFile}
      version={activeVersion}
      onVersionChange={(next) => {
        setServedVerdictConflict(undefined);
        setServedDecisionError(undefined);
        setServedSceneOverride(undefined);
        setDecidedNow(false);
        setVersion(next);
        const choices = servedChoicesOverride ?? sample.resultChoices;
        const match = choices?.find(({ version }) => version === next);
        if (match) setSelectedChoice(match.key);
      }}
      chapter={chapter}
      onChapterChange={setChapter}
      historyPage={outline?.historyPage}
      mode={mode}
      onModeChange={(next) => {
        servedCancel?.reset();
        setServedDecisionError(undefined);
        setDecidedNow(false);
        setMode(next);
      }}
      dialog={dialog}
      onDialogChange={(next) => {
        if (next) {
          setVerdictBasis(readBasis);
          setDecidedNow(false);
        }
        setServedDecisionError(undefined);
        setDialog(next);
      }}
      decisionOpen={decisionOpen}
      onDecisionOpenChange={(open) => {
        if (open) {
          setVerdictBasis(readBasis);
          setDecidedNow(false);
        }
        setServedDecisionError(undefined);
        setDecisionOpen(open);
      }}
      stepUp={stepUp}
      approvalStepUp={approvalStepUp}
      onStepUpChange={setStepUp}
      verdict={verdict}
      verdictReason={
        servedSnapshot?.verdictReason ??
        (verdict
          ? localVerdict?.reason
          : (recorded?.reason ?? sample.verdictReason))
      }
      earlierVerdicts={[
        ...earlierVerdicts.filter(
          ({ id }) =>
            !tookBackStanding || !acceptanceRemains || id !== acceptance.id,
        ),
        ...(tookBackStanding
          ? [state === "relayed-acceptance" ? acceptance : relayedReturn]
          : []),
      ].map((item) =>
        item.id && takenBack.includes(item.id) ? takenBackRelay(item) : item,
      )}
      takeBackVerdictIds={relayIds}
      decidedNow={decidedNow}
      reviewer={reviewer}
      cancelReason={cancelReason}
      cancelPending={servedCancel?.pending}
      cancelError={servedCancel?.error}
      cancelRefused={servedCancel?.refused}
      sponsorQuestions={
        record?.sentQuestions ??
        (record?.workSession && task?.href
          ? (record.workSession.state?.taskWork?.[task.href]?.questions?.filter(
              (item) => item.by === scene.viewer,
            ) ?? [])
          : sponsorQuestions)
      }
      answerRecord={answerRecord}
      undoable={answerRecord?.due !== undefined}
      tested={
        failedCheckLong
          ? fourteenTestedWithFailure
          : failedCheck
            ? failOneTested(boundTested)
            : boundTested
      }
      verifiedCount={
        outcomes[activeVersion]
          ? `${String(outcomes[activeVersion].filter(({ state }) => state === "passed").length)} of ${String(outcomes[activeVersion].length)} checked`
          : failedCheckLong
            ? undefined
            : (servedSnapshot?.verifiedCount ?? sample.verifiedCount)
      }
      stale={
        servedVerdictConflict?.kind === "version_changed" ||
        historical ||
        sample.stale
      }
      latestVersion={
        servedLatestVersion ??
        record?.task.version ??
        sample.latestVersion ??
        (sample.stale ? 2 : sample.version)
      }
      staleFromVersion={
        servedVerdictConflict?.kind === "version_changed"
          ? servedVerdictConflict.fromVersion
          : historical
            ? record.selectedVersion
            : sample.stale
              ? 1
              : undefined
      }
      navigate={navigate}
      onBack={
        goBack ??
        (() => {
          navigate(routePath("namespace", { namespace: "rowanfield" }));
        })
      }
      onRetry={() => {
        setReconnected(true);
      }}
      onLatest={() => {
        if (state === "served-version-changed") {
          setServedVerdictConflict(undefined);
          setServedDecisionError(undefined);
          setSelectedChoice("saved:2");
          setVersion(2);
          return;
        }
        if (historical && record.task.version !== undefined) {
          navigate(taskHref + "?view=review&v=" + String(record.task.version));
          return;
        }
        setVersionSeen(true);
      }}
      onVerdict={async (next, openVersion, note, details) => {
        if (
          state === "served-decline-duplicate" ||
          state === "served-already-decided" ||
          state === "served-version-changed" ||
          state === "served-own-party-contributor"
        ) {
          setServedDecisionError(undefined);
          setServedPendingVerdict(true);
          await new Promise((resolve) => window.setTimeout(resolve, 60));
          setServedPendingVerdict(false);
          if (state === "served-decline-duplicate") {
            const targetKey = details?.reasonText?.trim().toUpperCase();
            if (
              next === "declined" &&
              details?.reasonChoice === "duplicate" &&
              targetKey === "T-999"
            ) {
              const message = "T-999 isn’t a task in this space.";
              setServedDecisionError(message);
              return { ok: false, error: message };
            }
          }
          if (state === "served-already-decided") {
            const message =
              "Nothing new was recorded. R-77 was already returned by Miles Carter.";
            setServedVerdictConflict({
              kind: "already_decided",
              message,
              fromVersion: openVersion,
            });
            setServedSceneOverride({
              ...baseScene,
              facts: baseScene.facts.filter(
                ({ id, label }) => label !== "Waiting on" && id !== "wait",
              ),
              status: "returned",
              word: "Returned",
              tone: "risk",
              statusBy: "Miles Carter",
              verdictChannel: "on the web",
              verdictWords: true,
              verdictState: "changes_requested",
              verdictVersion: 1,
              verdictDate: "Nov 25",
              verdictTag: "Incomplete",
              why: "Miles Carter, Nov 25 · Incomplete",
              ask: undefined,
            });
            setDecidedNow(true);
            return {
              ok: false,
              error: message,
              conflict: "already_decided",
            };
          }
          if (state === "served-version-changed") {
            const message =
              "Nothing was recorded. T-78’s result is at v2; the answer was for v1.";
            setServedLatestVersion(2);
            setServedChoicesOverride([
              {
                key: "saved:2",
                label: "Attempt 2 · Version 2",
                version: 2,
                attempt: 2,
                kind: "saved",
                review: "to review",
                date: "Nov 25",
              },
              {
                key: "saved:1",
                label: "Version 1",
                version: 1,
                attempt: 1,
                kind: "saved",
                review: "returned",
                date: "Nov 24",
              },
            ]);
            setSelectedChoice("saved:1");
            setServedVerdictConflict({
              kind: "version_changed",
              message,
              fromVersion: 1,
            });
            return {
              ok: false,
              error: message,
              conflict: "version_changed",
            };
          }
          setLocalVerdict(
            webTaskVerdict(
              next,
              scene.viewer,
              scene.sponsor,
              note ?? taskVerdictReason(details),
              details,
            ),
          );
          if (next === "declined") {
            setServedSceneOverride({
              ...baseScene,
              status: "declined",
              word: "Declined",
              tone: "quiet",
              statusBy: scene.viewer,
              verdictChannel: "on the web",
              verdictWords: true,
              why:
                details?.reasonChoice === "duplicate" && details.reasonText
                  ? `declined: duplicate of ${details.reasonText.toUpperCase()} by ${scene.viewer} · just now`
                  : `declined by ${scene.viewer} · just now`,
              ask: undefined,
            });
          } else if (next === "accepted") {
            setServedSceneOverride({
              ...baseScene,
              status: "accepted",
              word: "Accepted",
              tone: "ok",
              statusBy: scene.viewer,
              verdictChannel: "on the web",
              verdictWords: true,
              why: `${scene.viewer.split(" ")[0] ?? scene.viewer}, on the web · just now`,
              ask: undefined,
            });
          } else {
            const cleanReason = (note ?? taskVerdictReason(details))?.trim();
            setServedSceneOverride({
              ...baseScene,
              status: "returned",
              word: "Returned",
              tone: "risk",
              statusBy: scene.viewer,
              verdictChannel: "on the web",
              verdictWords: true,
              why: cleanReason
                ? `returned by ${scene.viewer} · just now · ${cleanReason}`
                : `returned by ${scene.viewer} · just now`,
              ask: undefined,
            });
          }
          setDecidedNow(true);
          return { ok: true };
        }
        const reason = note ?? taskVerdictReason(details);
        if (historical || sample.stale || openVersion !== version) {
          setVersionSeen(true);
          return false;
        }
        if (
          record &&
          (verdictBasis.status !== readBasis.status ||
            verdictBasis.waiter !== readBasis.waiter ||
            verdictBasis.decision !== readBasis.decision ||
            !record.onVerdict(next, openVersion, reason, details))
        )
          return false;
        if (!record) {
          const actor =
            sample.scene.statusBy ??
            (sample.verdict === "accepted" ? sample.scene.viewer : undefined);
          const prior = localVerdict
            ? taskVerdictHistory(
                localVerdict,
                version,
                `local:${String(localPriorVerdicts.length)}`,
              )
            : actor &&
                !sample.earlierVerdicts.some(
                  (past) => past.version === version,
                ) &&
                (sample.verdict === "accepted" ||
                  sample.scene.word === "Accepted")
              ? {
                  id: `${taskHref}:${String(version)}:seed-accepted`,
                  who: actor,
                  version,
                  when: sample.scene.why.startsWith(
                    `${actor.split(" ")[0] ?? actor}, `,
                  )
                    ? sample.scene.why.slice(
                        (actor.split(" ")[0] ?? actor).length + 2,
                      )
                    : "",
                  words: [
                    `Accepted v${String(version)}`,
                    taskVerdictPartyMark({
                      actor,
                      ownAgentWork: actor === sample.scene.sponsor,
                    }),
                  ]
                    .filter(Boolean)
                    .join(" · "),
                  channel: sample.scene.verdictChannel ?? "",
                }
              : undefined;
          if (prior) setLocalPriorVerdicts((earlier) => [prior, ...earlier]);
        }
        setLocalVerdict(
          webTaskVerdict(next, scene.viewer, scene.sponsor, reason, details),
        );
        setDecidedNow(true);
        return true;
      }}
      onAnswer={(request, response, channel) => {
        const optionId = "optionId" in response ? response.optionId : undefined;
        const words =
          "text" in response
            ? response.text
            : request.options?.find(({ id }) => id === optionId)?.label;
        if (!words) return;
        const answer = {
          id: request.id,
          taskId: request.taskId,
          spaceId: request.spaceId,
          requestVersion: request.version,
          optionId,
          words,
          date: storyDate,
          due: "hold" in response ? Date.now() + responseDelay : undefined,
          channel,
        };
        updateAnswer(answer);
      }}
      onUndoAnswer={() => {
        updateAnswer(null);
      }}
      onApproval={(request, decision) => {
        updateAnswer({
          id: request.id,
          taskId: request.taskId,
          spaceId: request.spaceId,
          requestVersion: decision.version,
          words:
            decision.operation === "approve_request" ? "Approved" : "Declined",
          reason:
            decision.operation === "decline_request"
              ? decision.reason?.trim() || undefined
              : undefined,
          date: storyDate,
          channel: "on the web",
        });
      }}
      onReview={(name) => {
        if (
          record?.workSession &&
          record.workAccess &&
          task?.version !== undefined
        )
          changeTaskWork(record.workSession, record.workAccess, task, {
            kind: "review",
            reviewer: name,
            version: task.version,
          });
        else setReviewer(name);
      }}
      onTest={async (id, result, evidence, testedVersion) => {
        if (state === "served-check-error") {
          await new Promise((resolve) => window.setTimeout(resolve, 60));
          if (!checkErrorFailed.current) {
            checkErrorFailed.current = true;
            return { ok: false, error: "Couldn’t save check. Try again." };
          }
        }
        const source: readonly Tested[] =
          record?.resultVersions?.[testedVersion]?.tested ??
          outcomes[testedVersion] ??
          servedSnapshot?.tested ??
          (served || testedVersion !== 1
            ? sample.tested
            : sample.earlierTested);
        const next: Tested[] = source.map((item) => {
          if (item.id !== id) return item;
          const isLink =
            !/[\s\p{Cc}]/u.test(evidence) && /^https?:\/\//iu.test(evidence);
          const itemEvidence = item.evidence;
          const explicitEvidence = isLink ? evidence : undefined;
          const note = !isLink && evidence ? evidence : undefined;
          const outcomeEvidence =
            explicitEvidence ??
            (result === "passed" && !note ? itemEvidence : undefined);
          const priorOutcomes = item.outcomes ?? [];
          const addedOutcome = {
            id: `outcome-${String(priorOutcomes.length + 1)}`,
            pass: result === "passed",
            by: { kind: "person" as const, id: "reader", name: scene.viewer },
            at: "just now",
            evidence: outcomeEvidence,
            note,
            independent: true,
          };
          return {
            ...item,
            state: result,
            stateLine:
              result === "passed"
                ? `${scene.viewer} checked this`
                : `failure reported by ${scene.viewer}`,
            who: scene.viewer,
            when: "just now",
            words:
              note ??
              (explicitEvidence && explicitEvidence !== itemEvidence
                ? explicitEvidence
                : undefined),
            outcomes: [...priorOutcomes, addedOutcome],
          };
        });
        if (record?.onTestedChange) record.onTestedChange(testedVersion, next);
        else setOutcomes((prior) => ({ ...prior, [testedVersion]: next }));
        return { ok: true };
      }}
      onCancel={(reason) => {
        if (servedCancel) servedCancel.send();
        else if (record?.workSession && record.workAccess && task) {
          changeTaskWork(record.workSession, record.workAccess, task, {
            kind: "cancel",
            reason,
            at: Date.now(),
          });
          setMode("ask");
        } else setCancelReason(reason);
      }}
      onAskSponsor={
        served
          ? undefined
          : (topic, words) => {
              if (record?.workSession && record.workAccess && task)
                changeTaskWork(record.workSession, record.workAccess, task, {
                  kind: "question",
                  topic,
                  words,
                });
              else setSponsorQuestions((prior) => [...prior, { topic, words }]);
            }
      }
      onTakeBackVerdict={setTakeBack}
    />
  );
  const takeBackDialog = takeBack && (
    <TakeBackDialog
      phone={phone}
      effects={
        takeBack === acceptance.id
          ? pair
            ? tookBackStanding
              ? preview.returned
              : preview.earlier
            : preview.acceptance
          : acceptanceRemains
            ? preview.returnedWithAcceptance
            : preview.returned
      }
      onConfirm={() => {
        setTakenBack((prior) => [...prior, takeBack]);
        setTakeBack(undefined);
      }}
      onClose={() => {
        setTakeBack(undefined);
      }}
    />
  );

  if (record && !record.fullPage) return taskView;
  const taskArea = panel ? (
    <SidePanel
      pinned
      label={`Task ${scene.key}`}
      open={panelOpen}
      onOpenChange={setPanelOpen}
      contentKey={scene.key}
      onExpand={() => {
        setExpand(true);
      }}
      list={
        <TaskList
          scene={scene}
          open={panelOpen}
          onOpen={(key) => {
            if (key === scene.key) setPanelOpen(true);
            else navigate(taskAddress({ key, space: scene.space }));
          }}
        />
      }
    >
      {taskView}
    </SidePanel>
  ) : (
    taskView
  );
  if (stepUp && approvalStepUp && availability === "ready")
    return <SpaceStoryLinks navigate={navigate}>{taskView}</SpaceStoryLinks>;
  const framed = (
    <SampleAppFrame
      {...frame}
      viewer={
        record?.readerFrame?.viewer ??
        (person
          ? {
              name: person.name,
              email: person.email,
              initial: person.initial,
            }
          : frame.viewer)
      }
      area="spaces"
      section={addressUnavailable ? undefined : "tasks"}
      spaceId={addressUnavailable ? undefined : scene.space}
      spaces={
        addressUnavailable
          ? frame.spaces.filter(({ id }) => id !== scene.space)
          : frame.spaces
      }
      searchGroups={
        addressUnavailable
          ? frame.searchGroups.map((group) => ({
              ...group,
              items: group.items.filter(
                (item) =>
                  item.id !== scene.space &&
                  item.description !== selected?.name,
              ),
            }))
          : frame.searchGroups
      }
      breadcrumb={
        addressUnavailable
          ? undefined
          : {
              ancestors: [
                {
                  label: selected?.name ?? "Spaces",
                  href:
                    selected?.href ??
                    routePath("namespace", { namespace: "rowanfield" }),
                },
                ...(!panel && availability !== "loading"
                  ? [{ label: "Tasks", href: tasksHref }]
                  : []),
              ],
              current:
                panel || availability === "loading"
                  ? "Tasks"
                  : sample.long
                    ? "Task"
                    : scene.title,
            }
      }
      onNavigate={navigate}
      onSearchSelect={({ id }) => {
        if (record?.readerFrame?.searchGroups) navigate(id);
      }}
      onCreateSpace={() => {
        navigate(routePath("namespace", { namespace: "rowanfield" }));
      }}
      singleKeyShortcuts={shortcuts}
      onSingleKeyShortcutsChange={setShortcuts}
      scrollPhoneWorkspace
      phonePage={phone ? "full" : undefined}
      onSignOut={() => {
        navigate(routePath("sign_in"));
      }}
    >
      {goBack && (
        <Button variant="ghost" size={phone ? "touch" : "lg"} onClick={goBack}>
          Back
        </Button>
      )}
      {taskArea}
      {takeBackDialog}
    </SampleAppFrame>
  );
  return <SpaceStoryLinks navigate={navigate}>{framed}</SpaceStoryLinks>;
}

export type AddressedTaskVerdict = (
  key: string,
  verdict: Verdict,
  version: number,
  note?: string,
  details?: DecisionDetails,
) => boolean;

export type AddressedTaskTested = (
  href: string,
  version: number,
  tested: TaskPageViewProps["tested"],
) => void;

export interface TaskReviewSession {
  records: readonly Task[];
  results: TaskResultHistory;
  onVerdict: AddressedTaskVerdict;
  onTested: AddressedTaskTested;
}

export function AddressedTaskStory({
  href,
  phone,

  authority,
  records,
  answer,
  requestMembers,
  results,
  fileRecords,
  readerFrame,
  onVerdict,
  onTested,
  onBack,
  onNavigate,
}: {
  href: string;
  phone: boolean;

  authority: TaskAuthority;
  records?: readonly Task[];
  answer?: ControlledAnswer;
  requestMembers?: MemberState;
  results?: TaskResultHistory;
  fileRecords?: FileRecords;
  readerFrame?: TaskReaderFrame;
  onVerdict?: AddressedTaskVerdict;
  onTested?: AddressedTaskTested;
  onBack: () => void;
  onNavigate: (href: string) => void;
}) {
  const selected = addressedTask(href, authority, records);
  const canonical = linkedTaskStates[href.split(/[?#]/, 1)[0] ?? ""];
  const scenario = canonical
    ? taskSample(canonical, phone, false, false, [])
    : undefined;
  const original: Task | undefined =
    selected?.task ??
    (scenario
      ? {
          id: scenario.scene.id,
          spaceId: scenario.scene.spaceId,
          key: scenario.scene.key,
          title: scenario.scene.title,
          status: "working",
          group: "working",
          sponsor: scenario.scene.sponsor,
          agent: scenario.scene.agent,
          reason: scenario.scene.why,
          href: taskAddress(scenario.scene),
        }
      : undefined);
  const space = selected?.space ?? scenario?.scene.space;
  if (!original || !space)
    return <AddressStateView state="unknown" phone={phone} onBack={onBack} />;

  const url = new URL(href, "https://lorebay.example.com");
  const versions = results?.[url.pathname];
  const task = taskWithRecordedVerdict(original, results, authority);
  const permissions = reviewPermissions(task, authority);
  const canAct = authority.writable && authority.role !== "Viewer";
  return (
    <TaskRecordStory
      key={href}
      fullPage
      state={selected ? fixtureState(task) : (canonical ?? "working")}
      phone={phone}

      task={task}
      reader={authority.name}
      space={space}
      canAct={canAct}
      reviewOpen={url.searchParams.get("view") === "review"}
      requestedReview={url.searchParams.get("request") ?? undefined}
      canReview={permissions.mayReview}
      canAccept={permissions.mayAccept}
      answer={answer}
      requestMembers={requestMembers}
      resultVersions={versions}
      fileRecords={fileRecords}
      readerFrame={readerFrame}
      onTestedChange={
        onTested &&
        ((version, tested) => {
          if (canAct && task.version === version)
            onTested(url.pathname, version, tested);
        })
      }
      onClose={onBack}
      navigate={onNavigate}
      onVerdict={(verdict, version, note, details) => {
        if (!mayGiveTaskVerdict(task, authority, verdict, version, note))
          return false;
        return onVerdict?.(task.key, verdict, version, note, details) ?? false;
      }}
    />
  );
}
