import { settle as settleGoalLive } from "./goal-live";
import { storyRequestRecordKey } from "./story-records";
import { currentPersonalSpace } from "./personal-space-route";
import { defaultPersonalOwnerId, personalNamespaceId } from "./personal-space";
import { decisionActions, decisionVerb } from "./inbox";
import { matchRoute, routePath, type RouteId } from "../routes";
import { FrameWebBase } from "../shell/app-frame";
import { PageHeader } from "@lorebay/ui/page-header";
import { SettingsAddressVisit } from "../shell/settings-frame";
import {
  currentStoryReader,
  membersOf,
  mayReadSpace,
  leftStoryOrganization,
  partnerSpace,
  storyAppearance,
  sampleReader,
  storySpaceMembership,
} from "./story-account";
export {
  membersOf,
  mayReadSpace,
  signedInCanCreateSpace,
} from "./story-account";
import {
  StoryAppearanceOwner,
  storyFrameAppearance,
  useStoryAppearanceEffects,
} from "./story-appearance";
import {
  SampleRoute,
  SampleRouteRoot,
  SampleRouteScope,
  isSampleDestination,
  intersectSampleRouteScope,
  sampleNavigationAddress,
  sampleRouteAddress,
  packageRouteAddress,
  admittedSampleDestination,
  sourceStoryAddress,
  followSampleLink,
  useStoryVisits,
  subscribeStoryHistory,
  changeStoryVisit,
  inDestinationNamespace,
  hasStoryVisits,
  publishStoryHistory,
  RetainSampleRecord,
  type DestinationFrame,
  type DestinationOrigin,
} from "./sample-destination";
import { storyLinkHref } from "./story-pin-records";
import {
  RoutedReader,
  useSpaceStoryReader,
  type StoryReader,
} from "./story-reader";
export { useSpaceStoryReader } from "./story-reader";
import { StoryPinRegion } from "./story-pin-controls";
import {
  partnerAgent,
  SpaceStorySession,
  stressCrewPopulation,
  useSpaceStorySession,
  type StorySession,
  type EvidenceOrigin,
} from "./story-session";
export {
  partnerAgent,
  useProvidedStorySession,
  useSpaceStorySession,
  type StorySession,
} from "./story-session";
import {
  currentStoryGoal,
  currentStoryKnowledgeFile,
  currentStoryPinEntry,
  currentStoryOutlinePin,
  storyFilePinReadable,
} from "./story-pin-projection";
import { AddressStateView } from "../shell/not-found/address-state-view";
import type { AppFrameProps } from "../shell/app-frame";
import type {
  DecisionDetails,
  Outcome,
  Request,
} from "../views/spaces/requests/request";
import { requestActivity } from "../views/catch-up/notifications/inbox/activity";
import type { RequestTransfer } from "../views/spaces/requests/hand-off/hand-off-view";
import type { SponsorQuestion } from "../views/spaces/tasks/task-page/use-task";
import { statusWord } from "../views/spaces/tasks/tasks-list/task-appearance";
import type { Folder } from "../views/spaces/knowledge/library/model";
import type { TaskLiveScene } from "../views/spaces/outlines/task-live-view/model";
import type { WidgetKind } from "../views/home/home-page/catalog";
import type { HomeSpaceWidget } from "../views/home/home-page/home-page-view";
import { requestHref } from "../views/spaces/requests/request";
import { Rows } from "@lorebay/ui/widget-content";
import type { PageWidget } from "@lorebay/ui/widget-grid";
import { Button } from "@lorebay/ui/button";
import { world } from "@lorebay/ui/story-data";
import {
  ArrowLeft,
  Check,
  CircleAlert,
  ClipboardCheck,
  Flag,
  Tag,
  Wrench,
} from "lucide-react";
import {
  Activity,
  useId,
  lazy,
  Suspense,
  createContext,
  useContext,
  useEffect,
  useLayoutEffect,
  type MouseEvent,
  type ReactNode,
  type SetStateAction,
  useState,
} from "react";
import { everySurface, sampleCounts, sharedFrame } from "./frame";
import {
  agentSearchItem,
  frameSearchGroups,
  isFrameSearchItem,
  SampleAppFrame,
  SignedInFrameScope,
} from "./frame-search";
import {
  personalSettingsLinks,
  RoutedSettingsStory,
  rowanfieldSettingsLinks,
  SettingsStoryDestination,
} from "./settings";
import { GoalTermsOwner } from "./goal-findings";
import css from "./space-story-route.module.css";
import { partnerTask, requestInventory } from "./space-waiting";
import { taskAddress } from "./task-address";
import {
  sampleRequestChat,
  sampleRequestChatHint,
  type RequestChatConnection,
} from "./request-chat";
import {
  isTaskOutlineRequest,
  taskLiveFromRecord,
  taskLiveSample,
  type TaskLiveState,
} from "./task-live";
import { addressedGoalLive, goalConfirmationRecord } from "./goal-live";
import type { GoalListGoal } from "../views/spaces/goals/goals-list/goals-list-model";
import { goalForReader, goalWithRecordAction } from "./goal-findings";
import type { StoryOutcome } from "./story-session";
import { rosterSample, agentTask, crewAgentMembers } from "./people";
import { startLayout } from "./home";
import type { LinkedHome } from "./home-story";
import { currentHomeRecords } from "./space-home";
import {
  changeMemberAnswer,
  memberAnswerForRequest,
  memberRequestAnswerKey,
  contentWritable,
  currentSpaceAccess,
  framePerson,
  goalAfterMemberChange,
  goalOwnershipCandidates,
  goalOwnershipOffer,
  initialMemberState,
  offerGoalOwnership,
  recordGoalMembershipEffects,
  settleGoalOwnership,
  taskAfterAnswers,
  taskAnswerControls,
  taskAfterMemberChange,
  taskWithCurrentWork,
  type MemberAnswer,
  type MemberState,
  type SpaceAccess,
} from "./space-access";
import {
  assignmentWords,
  crewLaunchQuestionId,
  eligibleRequestRecipients,
} from "./request-assignment";
import {
  crewRequestRows,
  goalWithCrewPayment,
  recordCrewPayment,
} from "./crew-request-session";
import { files as fileRecords, filesResultTask } from "./space-files-data";
import { type FileViewRecord } from "../views/spaces/files/file-view/file-record";
import type { FileRecord as TaskFile } from "../views/spaces/tasks/task-page/files-model";
import type { Task as SpaceTask } from "../views/spaces/tasks/tasks-list/tasks-list-model";
import type { LibraryFile } from "./space-files-data";
import { tombstoneWords } from "./file-tombstone";
import { addressedSampleFile, fileFixtures, fileHref } from "./space-files";
import { sampleFileAddress } from "./file-address";
import {
  hasSpaceKnowledgeFile,
  readableSpaceKnowledgeEntry,
  spaceKnowledgeLocation,
  spaceKnowledgeRoot,
} from "./knowledge";
import {
  catalogPinSeed,
  fileCatalog,
  type Catalog,
} from "./space-file-catalog";
import type { AgentStoryRecord } from "./agent-view-story";
import type { SpaceData } from "./space-settings-story";
import { rosterFixtures } from "./space-members";
import { addressedGoal } from "./space-goals";
import { hasGoalMapSample } from "./goal-map";
import {
  cards,
  hasUnseenChanges,
  spaceStoryViewer,
  visibleCard,
} from "./spaces-shared";
import { projectSpaceStream } from "./space-stream";
import {
  addressedTask,
  crewRuleSupportTask,
  crewTaskResultHistory,
  fixtureState,
  listTaskFixtures,
  mayGiveTaskVerdict,
  pendingTaskRequests,
  recordAnswer,
  sponsorQuestionId,
  taskReviewRequestId,
  reviewPermissions,
  taskWithRecordedVerdict,
  taskVerdictHistory,
  webTaskVerdict,
  withTaskResult,
  withTaskVerdict,
  type TaskAuthority,
  type TaskResultHistory,
} from "./space-tasks";

const Agent = lazy(() =>
  import("./agent-view-story").then(({ AgentViewStory }) => ({
    default: AgentViewStory,
  })),
);
const AgentRoster = lazy(() =>
  import("./people-agents-story").then(({ PeopleAgentsStory }) => ({
    default: PeopleAgentsStory,
  })),
);
const Directory = lazy(() =>
  import("./directory-story").then(({ DirectoryStory }) => ({
    default: DirectoryStory,
  })),
);
const Feed = lazy(() =>
  import("./feed-story").then(({ FeedStory }) => ({ default: FeedStory })),
);
const SampleFileRows = lazy(() =>
  import("./file-view-story").then(({ SampleFileRows }) => ({
    default: SampleFileRows,
  })),
);
const FileDetail = lazy(() =>
  import("./file-view-story").then(({ FileViewStory }) => ({
    default: FileViewStory,
  })),
);
const Files = lazy(() =>
  import("./space-files-story").then(({ PinnedSpaceFilesStory }) => ({
    default: PinnedSpaceFilesStory,
  })),
);
const File = lazy(() =>
  import("./file-view-story").then(({ FileViewStory }) => ({
    default: FileViewStory,
  })),
);
const Goals = lazy(() =>
  import("./goals-list-story").then(({ GoalsListStory }) => ({
    default: GoalsListStory,
  })),
);
const Goal = lazy(() =>
  import("./goal-story").then(({ GoalStory }) => ({ default: GoalStory })),
);
const GoalLive = lazy(() =>
  import("./goal-live-story").then(({ GoalLiveStory }) => ({
    default: GoalLiveStory,
  })),
);
const History = lazy(() =>
  import("./goal-history-story").then(({ GoalHistoryStory }) => ({
    default: GoalHistoryStory,
  })),
);
const Home = lazy(() =>
  import("./home-story").then(({ HomeStory }) => ({ default: HomeStory })),
);
const Inbox = lazy(() =>
  import("./inbox-story").then(({ InboxStory }) => ({ default: InboxStory })),
);
const Knowledge = lazy(() =>
  import("./knowledge-story").then(({ KnowledgeStory }) => ({
    default: KnowledgeStory,
  })),
);
const KnowledgeEntry = lazy(() =>
  import("./knowledge-entry-story").then(({ KnowledgeEntryStory }) => ({
    default: KnowledgeEntryStory,
  })),
);
const Members = lazy(() =>
  import("./members-story").then(({ MembersStory }) => ({
    default: MembersStory,
  })),
);
const Overview = lazy(() =>
  import("./space-overview-story").then(({ SpaceOverviewStory }) => ({
    default: SpaceOverviewStory,
  })),
);
const Settings = lazy(() =>
  import("./space-settings-story").then(({ SpaceSettingsStory }) => ({
    default: SpaceSettingsStory,
  })),
);
const Task = lazy(() =>
  import("./task-story").then(({ TaskRecordStory }) => ({
    default: TaskRecordStory,
  })),
);
const TaskLive = lazy(() =>
  import("./task-live-story").then(({ TaskLiveStory }) => ({
    default: TaskLiveStory,
  })),
);
const Tasks = lazy(() =>
  import("./tasks-list-story").then(({ TasksListStory }) => ({
    default: TasksListStory,
  })),
);
const Profile = lazy(() =>
  import("./me-page").then(({ ProfileStory }) => ({ default: ProfileStory })),
);
const Notifications = lazy(() =>
  import("./me-page").then(({ NotificationSettingsStory }) => ({
    default: NotificationSettingsStory,
  })),
);
const PersonalNamespace = lazy(() =>
  import("./personal-first-space-story").then(({ PersonalNamespaceStory }) => ({
    default: PersonalNamespaceStory,
  })),
);
const PersonalDestination = lazy(() =>
  import("./personal-space-route").then(({ PersonalSpaceDestination }) => ({
    default: PersonalSpaceDestination,
  })),
);

const OrganizationMembers = lazy(() =>
  import("./members-story").then(({ OrgMembersStory }) => ({
    default: OrgMembersStory,
  })),
);

const Appearance = lazy(() =>
  import("./account-story").then(({ AppearanceStory }) => ({
    default: AppearanceStory,
  })),
);
const Security = lazy(() =>
  import("./account-story").then(({ SecurityStory }) => ({
    default: SecurityStory,
  })),
);
const Tokens = lazy(() =>
  import("./account-story").then(({ TokensStory }) => ({
    default: TokensStory,
  })),
);
const accountSections: Readonly<
  Record<string, typeof Appearance | typeof Security | typeof Tokens>
> = {
  [personalSettingsLinks.appearance]: Appearance,
  [personalSettingsLinks.security]: Security,
  [personalSettingsLinks.tokens]: Tokens,
};

export function SpaceStoryLinks({
  children,
  navigate,
  onLink,
  localRoutes,
}: {
  children: ReactNode;
  navigate: (href: string) => void;
  onLink?: (href: string, anchor: HTMLAnchorElement) => boolean;
  localRoutes?: readonly RouteId[];
}) {
  const base = useContext(FrameWebBase);
  const scope = useContext(SampleRouteScope);
  const session = useContext(SpaceStorySession);
  const reader = useSpaceStoryReader();
  const origin = {
    session,
    signedIn: reader?.signedIn,
    access: reader?.access,
  };
  function follow(event: MouseEvent<HTMLDivElement>) {
    followSampleLink(
      event,
      (href, anchor) => {
        const target = sampleRouteAddress(base, href, scope);
        if (
          !target ||
          (!admittedSampleDestination(target.href, scope, origin) &&
            (target.id === "knowledge_link" ||
              !localRoutes?.includes(target.id)))
        )
          return false;
        if (!onLink?.(target.href, anchor)) navigate(target.href);
        return true;
      },
      true,
    );
  }
  return (
    <div style={{ display: "contents" }} onClick={follow}>
      {children}
    </div>
  );
}

export function RoutedSpaceStory({
  session,
  navigate,
  children,
}: {
  session: StorySession;
  navigate: (href: string, replace?: boolean) => void;
  children: ReactNode;
}) {
  return (
    <SpaceStorySession.Provider value={session}>
      <SampleRoute.Provider value={navigate}>
        <RetainSampleRecord.Provider
          value={(href) => {
            navigate(href);
          }}
        >
          <SpaceStoryLinks navigate={navigate}>{children}</SpaceStoryLinks>
        </RetainSampleRecord.Provider>
      </SampleRoute.Provider>
    </SpaceStorySession.Provider>
  );
}

type StoryHistory = {
  sampleDestination?: string;
  previousDestination?: string;
  lastSpace?: string;
  backToStoryEntry?: boolean;
  sampleSearch?: undefined;
};

function storyHistory(): StoryHistory | null {
  return history.state as StoryHistory | null;
}

export function submittedTaskHref(task: SpaceTask) {
  if (!task.href || task.version === undefined) return task.href;
  const target = new URL(task.href, location.origin);
  if (!target.searchParams.has("view"))
    target.searchParams.set("view", "review");
  if (!target.searchParams.has("v"))
    target.searchParams.set("v", String(task.version));
  return target.pathname + target.search + target.hash;
}

export type TaskEvidence = { href: string; files: readonly TaskFile[] };

export function useSpaceStoryNavigation(initialSpace?: string) {
  const outer = useContext(SampleRoute);
  const scope = useContext(SampleRouteScope);
  const base = useContext(FrameWebBase);
  const [destination, setDestination] = useState(() =>
    outer ? undefined : sourceStoryAddress(),
  );
  useEffect(() => {
    if (outer) return;
    function update() {
      setDestination(sourceStoryAddress());
    }
    return subscribeStoryHistory(update);
  }, [outer]);
  function navigate(href?: string, replace = false) {
    if (href) {
      const target = sampleNavigationAddress(base, href, scope);
      if (!target) {
        if (
          !packageRouteAddress(href, {}) &&
          !sampleRouteAddress(base, href, {})
        )
          setDestination(href);
        return;
      }
      href = target.href;
    }
    if (outer && href) {
      outer(href, replace);
      return;
    }
    if (href === destination && !hasStoryVisits()) return;
    const entry = storyHistory();
    const previous = destination ?? initialSpace;
    const previousSpace = previous?.split("/")[2]?.split(/[?#]/u, 1)[0];
    const next: StoryHistory = {
      ...entry,
      sampleDestination: href,
      previousDestination: replace ? entry?.previousDestination : previous,
      sampleSearch: undefined,
      backToStoryEntry: replace ? entry?.backToStoryEntry : true,
      lastSpace:
        previous?.startsWith(
          routePath("namespace", { namespace: "rowanfield" }) + "/",
        ) &&
        previousSpace &&
        previousSpace !== "settings" &&
        previousSpace !== "spaces"
          ? previous
          : entry?.lastSpace,
    };
    if (replace) history.replaceState(next, "");
    else history.pushState(next, "");
    setDestination(href);
    publishStoryHistory();
  }
  return [destination, navigate] as const;
}
function storyTaskLiveSource(
  session: StorySession,
  outlineSpace: { id: string; href: string },
  key: string | undefined,
  version: string | null,
  task: SpaceTask | undefined,
  reader: TaskAuthority,
  isOutline: boolean,
) {
  const space = outlineSpace.id;
  const memberEffects = membersOf(session, space).state;
  const taskLiveState: TaskLiveState | undefined =
    space === "crew" && key === "T-19"
      ? version === "1"
        ? "kept-version"
        : version === null || version === "2"
          ? "default"
          : undefined
      : space === "crew" && key === "T-43" && !version
        ? "working"
        : undefined;
  const emailTask =
    task && space === "crew" && key === "T-22" && !version
      ? taskAfterMemberChange(task, memberEffects)
      : undefined;
  const emailLive =
    emailTask &&
    taskLiveFromRecord(
      emailTask,
      reader,
      outlineSpace,
      taskAfterAnswers(emailTask, memberEffects).status,
    );
  const specificLive =
    emailLive ?? (taskLiveState && taskLiveSample(taskLiveState));
  const activeTask =
    task && !version && isOutline
      ? projectSpaceTask(session, task, reader, memberEffects)
      : undefined;
  const genericLive =
    activeTask &&
    (activeTask.status === "working" || activeTask.status === "waiting")
      ? taskLiveFromRecord(activeTask, reader, outlineSpace)
      : undefined;
  const liveBase = specificLive ?? genericLive;
  return { liveBase, taskLiveState };
}

export function currentStoryTaskLive(
  session: StorySession,
  outlineSpace: { id: string; href: string },
  key: string | undefined,
  version: string | null,
  task: SpaceTask | undefined,
  reader: TaskAuthority,
  isOutline: boolean,

  addressedRequest?: string,
) {
  const space = outlineSpace.id;
  const memberEffects = membersOf(session, space).state;
  const { liveBase, taskLiveState } = storyTaskLiveSource(
    session,
    outlineSpace,
    key,
    version,
    task,
    reader,
    isOutline,
  );
  const taskQuestions =
    liveBase && isOutline
      ? taskOutlineQuestions(session, liveBase, {
          space,
          reader,
          reason: task?.reason,
          addressedRequest,
        })
      : undefined;
  const liveResult =
    task && liveBase && liveBase.version !== undefined
      ? {
          task: projectSpaceTask(session, task, reader),
          version: liveBase.version,
        }
      : undefined;
  const liveDecision = liveResult?.task.href
    ? memberEffects?.results[liveResult.task.href]?.[liveResult.version]
        ?.decision
    : undefined;
  const livePermissions =
    liveBase?.canReview &&
    liveResult &&
    liveResult.version === liveResult.task.version
      ? reviewPermissions(liveResult.task, reader)
      : undefined;
  const taskLive: TaskLiveScene | undefined = liveBase && {
    ...liveBase,
    viewer: reader.name,
    requests: taskQuestions?.requests ?? liveBase.requests,
    canReview: livePermissions?.mayAccept ?? false,
    canReturnOrDecline: livePermissions?.mayReview ?? false,
    ...(liveResult &&
      liveDecision && {
        verdict:
          liveDecision.verdict === "changes"
            ? ("returned" as const)
            : liveDecision.verdict,
        verdictReason: liveDecision.reason,
        verdictBy: liveDecision.actor,
        verdictWhen: taskVerdictHistory(liveDecision, liveResult.version, "")
          .when,
        status:
          liveDecision.verdict === "accepted"
            ? "Done"
            : liveDecision.verdict === "declined"
              ? "Declined"
              : "Working",
        terminal:
          liveDecision.verdict === "accepted" ? "done" : liveBase.terminal,
      }),
  };
  return { taskLive, taskQuestions, taskLiveState };
}

export function currentFileRecords(session: StorySession) {
  return (
    session.catalog &&
    Object.values(session.catalog.versions).map(({ record }) => record)
  );
}

export function spaceTaskAt(
  href: string,
  reader: TaskAuthority,
  catalog?: readonly LibraryFile[],
  retained?: readonly SpaceTask[],
) {
  const [, space, key] =
    new URL(href, "https://lorebay.example.com").pathname.match(
      /^\/rowanfield\/([^/]+)\/tasks\/([^/]+)/u,
    ) ?? [];
  if (!space || !key) return undefined;
  const landed = addressedTask(
    routePath("task", { namespace: "rowanfield", space, key }),
    reader,
    retained,
  );
  const submitted =
    space === "crew" ? filesResultTask(key, catalog) : undefined;
  if (!submitted) return landed;
  return {
    space,
    task: {
      ...landed?.task,
      ...submitted,
      reason: landed?.task.reason ?? submitted.reason,
    },
  };
}

export function projectSpaceTask(
  session: StorySession,
  task: SpaceTask,
  reader: TaskAuthority,
  effects = session.members.state,
) {
  const history = task.href?.startsWith(
    routePath("tasks", { namespace: "rowanfield", space: "crew" }) + "/",
  )
    ? crewTaskResultHistory(effects?.results)
    : effects?.results;
  const current = taskAfterAnswers(
    taskWithRecordedVerdict(
      taskAfterMemberChange(task, effects),
      history,
      reader,
    ),
    effects,
  );
  return pendingTaskRequests(current).reduce(
    (record, request) =>
      task.href && session.outcomes[task.href + "#request-" + request.id]
        ? recordAnswer(record, request.id)
        : record,
    current,
  );
}

export function spaceWidgetLayout(
  session: StorySession,
  spaceId: string,
  kind: "overview" | "files",
  initial: readonly PageWidget[],
) {
  const key = `${spaceId}:${kind}` as const;
  return [
    session.layouts[key] ?? initial,
    (next: SetStateAction<readonly PageWidget[]>) => {
      session.setLayouts((current) => ({
        ...current,
        [key]:
          typeof next === "function" ? next(current[key] ?? initial) : next,
      }));
    },
  ] as const;
}

function answeringTask(session: StorySession, request: Request, name: string) {
  if (request.target.section !== "tasks") return;
  const agentRecord = (session.agents ?? rosterSample("default")).find(
    ({ request: ask }) => ask?.id === (request.targetRequestId ?? request.id),
  );
  const fromAgent = agentRecord && agentTask(agentRecord);
  const { objectKey, spaceId, href } = request.target;
  const address = objectKey
    ? taskAddress({ space: spaceId, key: objectKey })
    : href;
  if (!address) return;
  const reader = { name, role: "Viewer", writable: false } as const;
  if (request.kind === "Question" && request.target.objectId)
    return roomTaskRecords(session, spaceId, reader).find(
      ({ recordId }) => recordId === request.target.objectId,
    );
  return (
    spaceTaskAt(address, reader, currentFileRecords(session))?.task ??
    (fromAgent?.href === address ? fromAgent : undefined) ??
    roomTaskRecords(session, spaceId, reader).find(
      ({ href }) => href === address,
    )
  );
}

function crewRequest(request: Request, effects?: MemberState) {
  if (request.target.spaceId !== "crew") return;
  const id = request.targetRequestId ?? request.id;
  return crewRequestRows(effects?.crewRequests).find((record) =>
    record.recordId
      ? request.recordId === record.recordId
      : record.id === id && record.target.href === request.target.href,
  );
}

function spaceAssignment(
  session: StorySession,
  request: Request,
  name: string,
  effects = membersOf(session, request.target.spaceId).state,
) {
  const source = answeringTask(session, request, name);
  const task =
    source &&
    (!request.target.objectId ||
      (source.recordId ?? source.id) === request.target.objectId)
      ? taskAfterMemberChange(taskWithCurrentWork(source, effects), effects)
      : undefined;
  const localId =
    task && request.kind === "Review"
      ? taskReviewRequestId(task)
      : (request.targetRequestId ?? request.id);
  const assignmentKey =
    (request.target.section === "goals" || request.kind === "Question"
      ? memberRequestAnswerKey(request)
      : undefined) ??
    (request.target.objectKey ??
      request.target.href ??
      request.target.spaceId) +
      ":" +
      localId;
  const crew = crewRequest(request, effects);
  const transfer =
    crew?.transfer ??
    effects?.passedRequests[assignmentKey] ??
    effects?.goalRequestTransfers[assignmentKey];
  const question = task?.requests?.find(({ id, recordId }) =>
    request.kind === "Question" && request.recordId
      ? recordId === request.recordId
      : id === localId,
  );
  const assigned =
    transfer?.name ??
    question?.answerer ??
    (request.kind === "Review" ? task?.waiter : undefined) ??
    request.assignedTo ??
    request.who ??
    world.me.name;
  return {
    task,
    assigned,
    assignedId:
      transfer?.id ??
      crew?.recipient ??
      question?.answererId ??
      request.assignedToId ??
      (task?.waiter === assigned ? task.waiterId : undefined),
    assignmentKey,
    localId,
    crew,
    prior: transfer?.assignment,
  };
}

export function spaceRequestAuthority(
  session: StorySession,
  request: Request,
  state: string,
  inherited: ReturnType<typeof useSpaceStoryReader>,
) {
  const viewer = inherited?.viewer ?? spaceStoryViewer(state);
  const space = request.target.spaceId;
  const effects = membersOf(session, space).read();
  const { access, writable } = requestReaderAccess(
    session,
    space,
    inherited,
    storyAccess(state, true),
    effects,
  );
  const reader = {
    name: viewer.name,
    role: access.role,
    writable,
  };
  const assignment = spaceAssignment(session, request, reader.name, effects);
  const { task, assigned } = assignment;
  const own =
    request.kind === "Review" && task
      ? reviewPermissions(task, reader).mayReview
      : assignment.assignedId
        ? assignment.assignedId === access.id
        : assigned === viewer.name;
  return {
    access,
    reader,
    assigned,
    assignedId: assignment.assignedId,
    task,
    own,
    canAct: own && writable && currentRequestPending(request, assignment),
  };
}

function requestReaderAccess(
  session: StorySession,
  space: string,
  reader: StoryReader | undefined,
  fallback: SpaceAccess,
  effects: MemberState | undefined,
) {
  const base = reader?.access ?? fallback;
  const rows = effects?.rows ?? rosterFixtures("default", space);
  const actor = rows.find(({ id, left }) => id === base.id && !left);
  const access = {
    ...base,
    role:
      (reader?.signedIn && !reader.signedIn.organizationRole) ||
      (reader?.spaceId === space && base.role === "Viewer") ||
      (!reader && base.role === "Viewer")
        ? ("Viewer" as const)
        : (actor?.role ?? ("Viewer" as const)),
  };
  return {
    access,
    actor,
    rows,
    writable:
      !!actor &&
      (reader?.writable ?? true) &&
      !reader?.namespaceHeld &&
      contentWritable(access) &&
      !(
        space === "crew" &&
        (session.settings?.archived || session.settings?.deleted)
      ),
  };
}

function currentRequestPending(
  request: Request,
  { task, localId, assigned }: ReturnType<typeof spaceAssignment>,
) {
  return (
    request.target.section !== "tasks" ||
    Boolean(
      task &&
      pendingTaskRequests(task).some(
        (pending) =>
          (request.kind === "Question" && request.recordId
            ? pending.recordId === request.recordId
            : pending.id === localId) &&
          pending.answerer === assigned &&
          (request.submittedVersion === undefined ||
            request.submittedVersion ===
              (request.kind === "Question"
                ? (pending.version ?? 1)
                : task.version)),
      ),
    )
  );
}

function sampleHoldUntil() {
  return Date.now() + 10_000;
}

type SpaceAnswerDetails = DecisionDetails & { passes?: readonly string[] };

export type SpaceAnswerResult =
  | { kind: "refused" }
  | { kind: "undone" }
  | { kind: "settled"; outcome: Outcome }
  | { kind: "held"; outcome: Outcome; until: number; optionId: string };

export function writeSpaceAnswer(
  session: StorySession,
  request: Request,
  state: string,
  inherited: ReturnType<typeof useSpaceStoryReader>,
  next?: Outcome,
  { pickedOptionId, reason, version, passes }: SpaceAnswerDetails = {},
): SpaceAnswerResult {
  const refused = { kind: "refused" } as const;
  const goal =
    request.goalAction === "confirm"
      ? currentRequestGoal(
          session,
          request,
          inherited?.viewer.name ?? spaceStoryViewer(state).name,
          true,
          inherited?.access.id,
        )
      : undefined;
  const basis = goal && goalConfirmationRecord(goal);
  if (
    request.goalAction === "confirm" &&
    (!basis || !matchesGoalConfirmation(request, goal))
  )
    return refused;
  const { access, reader, canAct } = spaceRequestAuthority(
    session,
    request,
    state,
    inherited,
  );
  if (!(next ? canAct : reader.writable) || savedSpaceRequest(session, request))
    return refused;
  const held = heldSpaceRequest(session, request, access);
  if (next ? !!held : !held) return refused;
  const members = membersOf(session, request.target.spaceId);
  if (request.kind === "Question") {
    const task = answeringTask(session, request, reader.name);
    if (
      pickedOptionId !== undefined &&
      !request.options?.some(
        (option) =>
          option.id === pickedOptionId && option.label === next?.answer,
      )
    )
      return refused;
    const taskId = task?.id ?? request.target.objectKey;
    if (!taskId) return refused;
    const id = request.targetRequestId ?? request.id;
    const until = pickedOptionId === undefined ? undefined : sampleHoldUntil();
    const recorded = changeMemberAnswer(
      members,
      task ?? request,
      id,
      access,
      next
        ? {
            id,
            taskId,
            spaceId: request.target.spaceId,
            requestVersion: request.submittedVersion ?? 1,
            optionId: pickedOptionId,
            words: next.answer,
            channel: "on the web",
            date: "Nov 25",
            due: until,
          }
        : null,
      undefined,
      request,
    );
    if (!recorded) return refused;
    if (!next) return { kind: "undone" };
    const accepted = memberAnswerForRequest(members.read(), request);
    if (!accepted) return refused;
    const outcome = answerReceipt(accepted);
    return until !== undefined && pickedOptionId !== undefined
      ? { kind: "held", outcome, until, optionId: pickedOptionId }
      : { kind: "settled", outcome };
  }
  if (!next) return refused;
  if (request.kind === "Approval" && crewRequest(request)) {
    if (
      !recordCrewPayment(
        members,
        access,
        next.verb,
        next.verb === "Declined" ? reason : undefined,
      )
    )
      return refused;
    const outcome = savedSpaceRequest(session, request, members.read());
    return outcome ? { kind: "settled", outcome } : refused;
  }
  if (request.goalAction === "ownership") {
    const offeredGoal = currentRequestGoal(session, request, reader.name, true);
    if (
      !offeredGoal ||
      offeredGoal.id !== request.target.objectId ||
      !request.recordId ||
      !request.askerId ||
      (next.verb !== "Accepted" && next.verb !== "Declined") ||
      !settleGoalOwnership(
        members,
        access,
        offeredGoal,
        {
          lead: request.askerId,
          offeredTo: request.assignedToId,
          recordId: request.recordId,
        },
        next.verb === "Accepted",
      )
    )
      return refused;
  }
  if (request.goalAction !== "confirm") {
    const outcome = {
      ...next,
      reason,
      actor: reader.name,
      actorId: access.id,
      at: Date.now(),
      channel: "on the web",
    };
    return session.settleRequest(requestOutcomeKey(request), outcome)
      ? { kind: "settled", outcome }
      : refused;
  }
  if (next.verb !== "Confirmed" && next.verb !== "Not yet") return refused;
  const accepted = new Set(passes);
  if (
    !goal ||
    !basis ||
    goal.ownerId !== access.id ||
    version === undefined ||
    version !== basis.revision ||
    (request.submittedVersion !== undefined &&
      request.submittedVersion !== version) ||
    accepted.size !== (passes?.length ?? 0) ||
    (next.verb === "Confirmed" &&
      (basis.ownerPasses.length !== accepted.size ||
        !basis.ownerPasses.every((id) => accepted.has(id))))
  )
    return refused;
  const changed =
    next.verb === "Confirmed"
      ? goalWithRecordAction(
          goal,
          {
            kind: "achieve",
            checks: goal.checks,
            checked: [...accepted],
            requestId: basis.request.id,
          },
          reader.name,
          access.id,
        )
      : goalWithRecordAction(
          goal,
          {
            kind: "defer",
            reason: reason ?? next.message ?? "",
            requestId: basis.request.id,
          },
          reader.name,
          access.id,
        );
  if (
    changed === goal ||
    (next.verb === "Confirmed" && changed.finished !== "Achieved")
  )
    return refused;
  const outcome = {
    ...next,
    actor: reader.name,
    actorId: access.id,
    reason,
    at: Date.now(),
    channel: "on the web",
    message: next.message ?? reason,
    confirmation: { revision: version, passes: [...accepted], goal },
  };
  if (!session.settleRequest(requestOutcomeKey(request), outcome))
    return refused;
  members.findings.change(goal, () => ({
    ...changed,
    settledConfirmationId: basis.request.recordId,
  }));
  return { kind: "settled", outcome };
}

function requestOutcomeKey(
  request: Pick<Request, "id" | "target" | "recordId" | "targetRequestId">,
) {
  return (
    memberRequestAnswerKey(request) ??
    (request.target.href ?? request.target.spaceId) +
      "#request-" +
      (request.targetRequestId ?? request.id)
  );
}

function matchesGoalConfirmation(
  request: Request,
  goal: GoalListGoal | undefined,
) {
  const basis = goal && goalConfirmationRecord(goal);
  return Boolean(
    goal &&
    basis &&
    request.recordId &&
    request.target.objectId === goal.id &&
    request.recordId === basis.request.recordId,
  );
}

function currentRequestGoal(
  session: StorySession,
  request: Request,
  reader: string,
  writable: boolean,
  readerId?: string,
) {
  const { target } = request;
  if (target.section !== "goals" || !target.href || !target.objectKey) return;
  const route = packageRouteAddress(target.href, {});
  if (
    route?.id !== "goal" ||
    route.params.namespace !== world.org.slug ||
    route.params.space !== target.spaceId ||
    route.params.key !== target.objectKey
  )
    return;
  const members = membersOf(session, target.spaceId);
  const source = addressedGoal(
    target.href,
    writable,
    reader,
    session.populationScene === "goal-achieved" ? "goal-achieved" : undefined,
    readerId,
  );
  const current = members.findings.readCurrent(
    source,
    target.spaceId,
    target.objectKey,
  );
  if (
    current &&
    (target.objectId
      ? current.id === target.objectId
      : current.href === target.href)
  )
    return goalAfterMemberChange(
      { ...current, mayCheck: writable },
      members.read(),
      reader,
      readerId,
    );
}

function answerReceipt(answer: MemberAnswer): StoryOutcome {
  return {
    verb: "Answered",
    answer: answer.words,
    actor: answer.actorName,
    actorId: answer.actorId,
    at: answer.settledAt ?? answer.pickedAt,
    channel: answer.channel,
    optionId: answer.optionId,
    reason: answer.reason,
    requestVersion: answer.requestVersion,
    replacedPick: answer.replacedPick,
    ...(answer.replacedPick &&
      answer.pickedAt !== undefined && {
        message: `Already answered by ${answer.actorName} ${answer.channel} at ${new Date(answer.pickedAt).toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" })}: ${answer.words}`,
      }),
  };
}

export function heldSpaceRequest(
  session: StorySession,
  request: Request,
  reader: Pick<SpaceAccess, "id">,
) {
  const answer = memberAnswerForRequest(
    membersOf(session, request.target.spaceId).state,
    request,
  );
  return answer &&
    answer.actorId === reader.id &&
    answer.due !== undefined &&
    answer.due > Date.now()
    ? {
        outcome: answerReceipt(answer),
        until: answer.due,
        at: answer.pickedAt,
        optionId: answer.optionId,
      }
    : undefined;
}

export function savedSpaceRequest(
  session: StorySession,
  request: Request,
  effects = membersOf(session, request.target.spaceId).state,
): StoryOutcome | undefined {
  const key = request.target.objectKey;
  const crew = crewRequest(request, effects);
  if (crew && !crew.open) {
    if (crew.withdrawal) return { verb: "Withdrawn", answer: crew.withdrawal };
    const payment = effects?.crewRequests.payment;
    if (!crew.leadOnly && payment)
      return {
        verb: payment.verb,
        answer: request.target.title,
        actor: payment.actor,
        actorId: payment.actorId,
        message: payment.reason,
        reason: payment.reason,
        channel: "on the web",
        at: Date.parse(payment.at),
      };
    return {
      verb: "Reviewed",
      answer: request.target.title,
      actor: effects?.crewRequests.reviewSettlement?.actor,
    };
  }
  const address = request.target.href?.split(/[?#]/u, 1)[0];
  const decisions = address ? effects?.results[address] : undefined;
  const submittedVersion = request.submittedVersion;
  const settled =
    submittedVersion === undefined
      ? undefined
      : decisions?.[submittedVersion]?.decision;
  if (settled) {
    const verb = {
      accepted: "Accepted",
      changes: "Changes requested",
      declined: "Declined",
    }[settled.verdict];
    return {
      verb,
      answer: request.target.title,
      actor: settled.actor,
      message: settled.reason,
      reason: settled.reason,
      details: settled.details,
      operation:
        settled.verdict === "accepted"
          ? "accept_task"
          : settled.verdict === "changes"
            ? "return_task"
            : "decline_task",
      at: Date.parse(settled.at),
      channel: "on the web",
    };
  }
  const recorded = memberAnswerForRequest(effects, request);
  if (recorded && recorded.due === undefined) return answerReceipt(recorded);
  const outcome = session.requestOutcome(requestOutcomeKey(request));
  if (outcome) return outcome;
  const effectKey =
    (request.target.section === "goals" || request.kind === "Question"
      ? memberRequestAnswerKey(request)
      : undefined) ??
    `${key ?? request.target.href ?? request.target.spaceId}:${request.targetRequestId ?? request.id}`;
  const withdrawn =
    effects?.withdrawnTaskRequests[effectKey] ??
    effects?.withdrawnGoalRequests[effectKey];
  const agentRemoved =
    request.target.spaceId === "crew" &&
    crewAgentMembers.some(({ name }) => name === request.asker) &&
    !activeCrewAgents(session).some(({ name }) => name === request.asker);
  if (
    withdrawn ||
    (request.target.spaceId === "crew" && session.settings?.archived) ||
    agentRemoved
  )
    return {
      verb: "Withdrawn",
      answer:
        withdrawn ?? "The asking agent is no longer connected to this space.",
    };
}

export function projectAgentRequest(
  session: StorySession,
  record: AgentStoryRecord,
  state: string,
  inherited: StoryReader | undefined,
): AgentStoryRecord {
  if (!record.request) return record;
  const outcome = savedSpaceRequest(session, record.request);
  if (outcome)
    return {
      ...record,
      status: outcome.verb === "Withdrawn" ? "Idle" : "Working",
      line:
        outcome.verb === "Withdrawn"
          ? outcome.answer
          : (record.task?.title ?? record.line),
    };
  const { assigned, reader } = spaceRequestAuthority(
    session,
    record.request,
    state,
    inherited,
  );
  return assigned === reader.name
    ? record
    : {
        ...record,
        status: "Waiting on another person",
        statusLabel: `Waiting on ${assigned}`,
      };
}

export function mayReadSignedInSpace(
  session: StorySession,
  space: string,
  reader: SignedInStoryReader,
) {
  return Boolean(storySpaceMembership(session, reader, space));
}

function signedInSpaceAccess(
  session: StorySession,
  spaceId: string,
  reader: SignedInStoryReader,
) {
  return storySpaceMembership(session, reader, spaceId);
}

function signedInAgentSponsor(reader: SignedInStoryReader) {
  return reader.organizationRole
    ? [...world.people].find(({ id }) => id === reader.access.id)?.name
    : undefined;
}

function signedInAgentAccess(reader: SignedInStoryReader, personal = false) {
  const sponsor = signedInAgentSponsor(reader);
  return ({ sponsor: owner }: AgentStoryRecord) =>
    !personal && sponsor === (owner ?? world.me.name);
}

function signedInOwnAgents(
  session: StorySession | undefined,

  reader: SignedInStoryReader,
): readonly AgentStoryRecord[] {
  return (session?.agents ?? rosterSample("default")).filter(
    signedInAgentAccess(reader),
  );
}

export function useSignedInOwnAgents(reader?: SignedInStoryReader) {
  const session = useContext(SpaceStorySession);
  return reader
    ? signedInOwnAgents(session, reader).map((agent) =>
        session && agent.request && savedSpaceRequest(session, agent.request)
          ? { ...agent, request: undefined }
          : agent,
      )
    : [];
}

function currentKnowledgeSearchGroups(
  session: StorySession,
  readerId: string,
  groups: NonNullable<AppFrameProps["searchGroups"]>,
): NonNullable<AppFrameProps["searchGroups"]> {
  return groups.map((group) => {
    if (group.id !== "knowledge" && group.id !== "files") return group;
    return {
      ...group,
      items: group.items.filter((item) => {
        if (!isFrameSearchItem(item) || !item.space) return true;
        const root = session.knowledge[`${readerId}:${item.space}`];
        if (!root) return true;
        if (group.id === "knowledge") {
          const known = world.knowledge.find(
            ({ space, path }) =>
              item.href ===
              routePath("knowledge", {
                namespace: world.org.slug,
                space: space,
                path: path,
              }),
          );
          return (
            !known ||
            readableSpaceKnowledgeEntry(root, known.path)?.id === known.id
          );
        }
        const entryFile = world.files.find(
          (file) =>
            file.directory.startsWith("knowledge/") &&
            sampleFileAddress(file) === item.href,
        );
        return !entryFile || hasSpaceKnowledgeFile(root, entryFile);
      }),
    };
  });
}

export function signedInSearchGroups(
  session: StorySession,

  spaces: AppFrameProps["spaces"],
  reader: SignedInStoryReader,
): AppFrameProps["searchGroups"] {
  const catalog = currentFileRecords(session);
  const targets = new Map(
    spaces.flatMap(({ id, href, name }) => {
      const access = signedInSpaceAccess(session, id, reader);
      if (!access) return [];
      const authority: TaskAuthority = {
        name: reader.viewer.name,
        role: access.role,
        writable: contentWritable(access),
      };
      return [
        [
          id,
          {
            href,
            name,
            authority,
            tasks: roomTaskRecords(session, id, authority),
          },
        ] as const,
      ];
    }),
  );
  const groups = frameSearchGroups(everySurface, {
    viewer: reader.viewer.name,
    namespaceId:
      reader.organizationRole || reader.fixtureSpace
        ? world.org.slug
        : reader.personal,
    allowedSpaces: targets.keys(),
  });
  return currentKnowledgeSearchGroups(
    session,
    reader.access.id,
    groups,
  ).flatMap((group) => {
    if (group.id === "agents") {
      const items = signedInOwnAgents(session, reader).map((agent) => {
        const space = agent.spaces.find(({ id }) => targets.has(id));
        const target = space && targets.get(space.id);
        return agentSearchItem(
          agent,
          space && target ? { id: space.id, name: target.name } : undefined,
        );
      });
      return items.length ? [{ ...group, items, ownAgents: false }] : [];
    }
    const items = group.items.flatMap((item) => {
      if (
        !reader.organizationRole &&
        (item.id.startsWith("namespace-setting:") ||
          item.id === "page:spaces" ||
          item.id === "join-prompt")
      )
        return [];
      if (!isFrameSearchItem(item) || !item.space) return [item];
      const target = targets.get(item.space);
      if (!target) return [];
      const spaceHref = routePath("space", {
        namespace: world.org.slug,
        space: item.space,
      });
      const href =
        item.href === spaceHref || item.href.startsWith(`${spaceHref}/`)
          ? target.href + item.href.slice(spaceHref.length)
          : item.href;
      if (
        item.section === "goals" &&
        !addressedGoal(
          item.href,

          target.authority.writable,
          reader.viewer.name,
        )
      )
        return [];
      if (
        item.section === "tasks" &&
        !spaceTaskAt(item.href, target.authority, catalog, target.tasks)
      )
        return [];
      const id =
        group.id === "spaces" ||
        item.section === "goals" ||
        item.section === "tasks"
          ? href
          : item.id;
      return [{ ...item, id, href }];
    });
    if (!items.length) return [];
    return group.id === "settings" && !reader.organizationRole
      ? [{ ...group, items, namespaceSettings: false }]
      : [{ ...group, items }];
  });
}

export function activeCrewAgents(
  session: StorySession,
  connected = session.settings?.connected,
) {
  const population =
    session.populationScene === "worst-case"
      ? stressCrewPopulation
      : crewAgentMembers;
  return population.filter(({ id, name, sponsor }) => {
    const current = session.agents?.find((agent) => agent.id === id);
    const membership = session.members.state?.rows.find(
      ({ name }) => name === sponsor,
    );
    return (
      !membership?.left &&
      (membership?.agents.some((agent) => agent.id === id) ?? true) &&
      (connected?.includes(name) ?? true) &&
      (current?.spaces.some(({ id }) => id === "crew") ?? true)
    );
  });
}

const registryAgents = new Set(rosterSample("default").map(({ id }) => id));

export function spaceRequestConnections(
  session: StorySession | undefined,
  space: string,
  effects = session && membersOf(session, space).state,
): readonly RequestChatConnection[] {
  const settings = space === "crew" ? session?.settings : undefined;
  if (settings?.archived || settings?.deleted) return [];
  const rows = effects?.rows ?? rosterFixtures("default", space);
  const population = space === partnerSpace.id ? [partnerAgent] : world.agents;
  return population.flatMap((agent) => {
    const current = session?.agents?.find(({ id }) => id === agent.id);
    const membership = current?.spaces.find(({ id }) => id === space);
    if (
      (current
        ? !membership ||
          membership.role === "Viewer" ||
          current.connection !== "live"
        : session?.agents && registryAgents.has(agent.id)) ||
      (settings && !settings.connected.includes(agent.name))
    )
      return [];
    const member = rows.find(
      ({ left, agents }) => !left && agents.some(({ id }) => id === agent.id),
    );
    const connected = member?.agents.find(({ id }) => id === agent.id);
    return member &&
      member.role !== "Viewer" &&
      connected &&
      connected.role !== "Viewer" &&
      !connected.join
      ? [{ ...agent, ...current, sponsor: member.name, sponsorId: member.id }]
      : [];
  });
}

export type SpaceHomeWidgetKind =
  WidgetKind | "returned" | "review-files" | "evidence";

function scopedReturnedHomeKind(space: string) {
  return `${space}:returned`;
}

export function addSpaceWidgetToHome(
  session: StorySession,
  kind: SpaceHomeWidgetKind,
  space: string,
) {
  session.setHomeLayout((previous) => {
    const layout = previous ?? startLayout("balanced");
    const id = `${space}-${kind}`;
    if (layout.items.some((item) => item.id === id)) return layout;
    const homeKind =
      kind === "returned" && (space === "ops" || space === "research")
        ? scopedReturnedHomeKind(space)
        : kind;
    return {
      ...layout,
      items: [
        ...layout.items,
        {
          id,
          kind: homeKind,
          size: "M",
          scope: [space],
          subjectSpaceId: space,
        },
      ],
    };
  });
}

function spaceHomeWidgets(
  session: StorySession,
  reader: TaskAuthority,
  readerId: string,
  open: (href: string) => void,
  href: string,
): Readonly<Record<string, HomeSpaceWidget>> {
  const catalog = session.catalog;
  const files = catalog
    ? Object.values(catalog.versions).map(({ record }) => record)
    : fileRecords;
  const taskKeys = [...new Set(files.map(({ task }) => task).filter(Boolean))];
  const results = taskKeys.flatMap((key) => {
    const task = filesResultTask(key, files);
    return task ? [projectSpaceTask(session, task, reader)] : [];
  });
  const scopedReturned = Object.fromEntries(
    world.spaces
      .filter(({ id }) => id === "ops" || id === "research")
      .map(({ id, name }) => {
        const readable = mayReadSpace(session, id, readerId);
        const tasks = readable
          ? worldSpaceTasks(session, id, reader).filter(
              ({ status }) => status === "returned" || status === "failed",
            )
          : [];
        const widget: HomeSpaceWidget = {
          title: `Returned and failed · ${name}`,
          icon: CircleAlert,
          onOpen: () => {
            open(routePath("tasks", { namespace: world.org.slug, space: id }));
          },
          body: !readable ? (
            <p>You can’t view this widget.</p>
          ) : tasks.length ? (
            <Rows
              rows={tasks.map((task) => ({
                id: task.key,
                title: task.title,
                note: statusWord(task),
                open: () => {
                  open(
                    routePath("task", {
                      namespace: "rowanfield",
                      space: id,
                      key: task.key,
                    }),
                  );
                },
              }))}
            />
          ) : (
            <p>Nothing returned or failed</p>
          ),
        };
        return [scopedReturnedHomeKind(id), widget];
      }),
  );
  return {
    ...scopedReturned,
    "review-files": {
      title: "To review",
      icon: ClipboardCheck,
      onOpen: () => {
        open(routePath("files", { namespace: world.org.slug, space: "crew" }));
      },
      body: (
        <Rows
          rows={results
            .filter(({ status }) => status === "to review")
            .map((task) => ({
              id: task.key,
              title: task.title,
              note: `Version ${String(task.version)} · ${task.agent}`,
              open: () => {
                open(href + "/tasks/" + task.key + "?view=review");
              },
            }))}
        />
      ),
    },
    evidence: {
      title: "Evidence for checks",
      icon: Check,
      onOpen: () => {
        open(href + "/files");
      },
      body: (
        <Rows
          rows={files
            .filter(({ evidence }) => evidence)
            .map((file) => ({
              id: file.id,
              title: file.evidence,
              note: file.title,
              open: () => {
                open(
                  routePath("file", {
                    namespace: world.org.slug,
                    space: "crew",
                    path: `${file.task}/${file.filename}`,
                  }) +
                    "?v=" +
                    String(file.pinned ?? file.version),
                );
              },
            }))}
        />
      ),
    },
    returned: {
      title: "Returned and failed",
      icon: CircleAlert,
      onOpen: () => {
        open(routePath("tasks", { namespace: world.org.slug, space: "crew" }));
      },
      body: (
        <Rows
          rows={results
            .filter(
              ({ status }) => status === "returned" || status === "failed",
            )
            .map((task) => ({
              id: task.key,
              title: task.title,
              note: task.reason,
              open: () => {
                open(href + "/tasks/" + task.key);
              },
            }))}
        />
      ),
    },
  };
}

export function recordSpaceVerdict(
  session: StorySession,
  task: NonNullable<ReturnType<typeof filesResultTask>>,
  reader: TaskAuthority,
  verb: Parameters<typeof mayGiveTaskVerdict>[2],
  version: number,
  reason?: string,
  details?: DecisionDetails,
) {
  const scope = task.href && matchRoute(task.href)?.params;
  if (
    !scope ||
    scope.namespace !== world.org.slug ||
    !scope.space ||
    scope.key !== task.key
  )
    return false;
  const space =
    scope.space === session.settings?.slug
      ? "crew"
      : (historicalSpaceSlugs[scope.space] ?? scope.space);
  const members = membersOf(session, space);
  const history = (saved: TaskResultHistory | undefined) =>
    space === "crew" ? crewTaskResultHistory(saved) : saved;
  const catalog = space === "crew" ? session.readCatalog() : undefined;
  if (catalog) {
    const files = Object.values(catalog.versions).map(({ record }) => record);
    const filed = filesResultTask(task.key, files);
    if (filed && filed.version !== version) return false;
  }
  const decision = webTaskVerdict(
    verb,
    reader.name,
    task.sponsor,
    reason,
    details,
  );
  return members.update((previous) => {
    const state = previous ?? initialMemberState("default", undefined, space);
    const latest = taskWithRecordedVerdict(
      taskAfterMemberChange(task, state),
      history(state.results),
      reader,
    );
    return mayGiveTaskVerdict(latest, reader, verb, version, decision.reason)
      ? { ...state, results: withTaskVerdict(state.results, latest, decision) }
      : previous;
  });
}

export type SpaceStoryContext = {
  name: string;
  slug: string;
  about: string;
  archived: boolean;
  archive?: { by: string; date: string };
  deleted: boolean;
  connectedAgents: readonly string[];
  icon?: keyof typeof spaceGlyphs;
  color?: keyof typeof spaceColors;
  formerSlugs?: readonly string[];
};
export const spaceGlyphs = { tag: Tag, flag: Flag, wrench: Wrench };
export const spaceColors = {
  Teal: "tint-1",
  Sand: "tint-2",
  Clay: "tint-3",
} as const;

export function currentSpaceFrame(
  session: StorySession,
  frame: typeof sharedFrame,
  space = session.settings && settingsSpaceContext(session.settings),
  name: string = world.me.name,
  pending = personalRequestQueue(session, name).pending,
) {
  const spaces = frame.spaces.flatMap((item) => {
    const waiting = pending.filter(
      ({ target }) => target.spaceId === item.id,
    ).length;
    const changed = cards.some((card) => {
      if (card.space !== item.id || card.pending) return false;
      const visible = visibleCard(
        projectSpaceStream(card, session, name),
        session.mute,
      );
      return visible && hasUnseenChanges(visible, session.seen);
    });
    if (item.id !== "crew") return [{ ...item, waiting, changed }];
    if (space?.archived || space?.deleted) return [];
    return [
      {
        ...item,
        changed,
        name: space?.name ?? item.name,
        href: space
          ? routePath("space", { namespace: "rowanfield", space: space.slug })
          : item.href,
        icon: space?.icon ?? item.icon,
        tint:
          space?.color === "Sand"
            ? (2 as const)
            : space?.color === "Clay"
              ? (3 as const)
              : item.tint,
        waiting,
      },
    ];
  });
  const partner = session.partnerMembers.state;
  const crew = frame.spaces.find((item) => item.id === "crew");
  if (partner && crew)
    spaces.push({
      ...crew,
      ...partnerSpace,
      href: routePath("space", {
        namespace: "rowanfield",
        space: partnerSpace.id,
      }),
      lead: true,
      waiting: pending.filter(
        ({ target }) => target.spaceId === partnerSpace.id,
      ).length,
    });
  return {
    spaces,
    counts: sampleCounts(pending.length, spaces),
    searchGroups: currentKnowledgeSearchGroups(
      session,
      [...world.people].find((person) => person.name === name)?.id ??
        world.me.personal,
      frame.searchGroups,
    ),
  };
}

export function signedInStoryFrame(
  session: StorySession,
  base: typeof sharedFrame,
  reader: SignedInStoryReader,
  space?: SpaceStoryContext,
  readOnly = false,
  pending = personalRequestQueue(
    session,

    reader.viewer.name,
    reader,
  ).pending,
) {
  const frame = currentSpaceFrame(
    session,
    base,
    space,
    reader.viewer.name,
    pending,
  );
  return {
    ...frame,
    viewer: reader.viewer,
    spaces: frame.spaces.flatMap((item) => {
      const access = signedInSpaceAccess(session, item.id, reader);
      return access
        ? [
            {
              ...item,
              lead:
                !readOnly &&
                (access.role === "Owner" || access.role === "Admin"),
            },
          ]
        : [];
    }),
  };
}

export function roomTaskRecords(
  session: StorySession,
  space: string,

  reader?: TaskAuthority,
): SpaceTask[] {
  const base = listTaskFixtures("default", reader, space);
  const effects = membersOf(session, space).state;

  const tasks = new Map(base.map((task) => [task.key, task]));
  const scoped = (session.agents ?? rosterSample("default")).map(agentTask);
  if (space === "crew") {
    scoped.push(crewRuleSupportTask);
    for (const task of crewOverviewReviews) tasks.set(task.key, task);
    const files = currentFileRecords(session) ?? fileRecords;
    for (const key of new Set(files.map((file) => file.task))) {
      const submitted = filesResultTask(key, files);
      if (!submitted) continue;
      const existing = tasks.get(key);
      tasks.set(key, {
        ...existing,
        ...submitted,
        reason: existing?.reason ?? submitted.reason,
      });
    }
  }
  if (
    space === partnerSpace.id &&
    (session.populationScene === "setup-with-request" ||
      session.populationScene === "setup-personal-line")
  )
    scoped.push(partnerTask);
  for (const task of scoped) {
    if (
      task?.href?.startsWith(
        routePath("tasks", { namespace: "rowanfield", space }) + "/",
      ) &&
      !tasks.has(task.key)
    )
      tasks.set(task.key, task);
  }
  for (const entry of Object.values(effects?.departedTasks ?? {}))
    if (!tasks.has(entry.task.key)) tasks.set(entry.task.key, entry.task);
  for (const href of Object.keys(effects?.taskWork ?? {})) {
    const route = matchRoute(href);
    if (
      route?.id !== "task" ||
      route.params.space !== space ||
      !route.params.key ||
      tasks.has(route.params.key)
    )
      continue;
    const addressed = addressedTask(
      href,
      reader ?? { name: world.me.name, role: "Viewer", writable: false },
    );
    if (addressed) tasks.set(addressed.task.key, addressed.task);
  }
  return [...tasks.values()].map((task) => taskWithCurrentWork(task, effects));
}

const crewOverviewReviews = [
  {
    id: "T-36",
    spaceId: "crew",
    key: "T-36",
    href: routePath("task", {
      namespace: "rowanfield",
      space: "crew",
      key: "T-36",
    }),
    title: "Partner call script",
    reason: "The script follows the Crew plan sheet.",
    agent: "Harbor",
    agentId: "harbor",
    sponsor: "Miles Carter",
    group: "review",
    status: "to review",
    goal: "G-1",
    goalLabel: "Crew launch",
    waiter: "Miles Carter",
    result: "partner-call-script.md",
    version: 1,
    age: "5 d",
    minutes: 5 * 1440,
  },
  {
    id: "T-39",
    spaceId: "crew",
    key: "T-39",
    href: routePath("task", {
      namespace: "rowanfield",
      space: "crew",
      key: "T-39",
    }),
    title: "Coupon export",
    reason: "The export lists the coupons to retire.",
    agent: "Quill",
    agentId: "quill",
    sponsor: "Priya Nair",
    group: "review",
    status: "to review",
    goal: "G-4",
    goalLabel: "Crew pricing page",
    waiter: "Priya Nair",
    result: "coupon-export.csv",
    version: 1,
    age: "1 d",
    minutes: 1440,
  },
] satisfies readonly SpaceTask[];

function worldSpaceTasks(
  session: StorySession,
  space: string,

  reader: TaskAuthority,
) {
  const keys = new Set(
    world.tasks.filter((task) => task.space === space).map(({ key }) => key),
  );
  const effects = membersOf(session, space).state;
  return roomTaskRecords(session, space, reader)
    .filter(({ key }) => keys.has(key))
    .map((task) => projectSpaceTask(session, task, reader, effects));
}

function confirmationInventoryRequest(
  template: Request,
  goal: GoalListGoal,
  basis: NonNullable<ReturnType<typeof goalConfirmationRecord>>,
): Request {
  const { preview } = basis;
  const passed = preview.checks.filter(
    ({ state }) => state === "passed",
  ).length;
  return {
    ...template,
    id: basis.request.id,
    recordId: basis.request.recordId,
    targetRequestId: basis.request.id,
    submittedVersion: basis.revision,
    age: basis.request.age,
    minutes: basis.request.minutes,
    question: basis.request.question,
    asker: basis.request.asker,
    askerId: basis.request.askerId,
    target: {
      ...template.target,
      spaceId: goal.spaceId,
      section: "goals",
      objectKey: goal.key,
      objectId: goal.id,
      href: goal.href,
      title: goal.title,
    },
    assignedTo: basis.request.decider,
    assignedToId: goal.ownerId,
    goalFact: {
      owner: goal.owner,
      passed,
      total: preview.checks.length,
      due: goal.due ?? template.goalFact?.due ?? "",
    },
    achievement: {
      checks: preview.checks.map((row) => ({
        key: row.key,
        text: row.wording.parts
          .map((part) => ("quoted" in part ? part.quoted : part.inferred))
          .join(""),
        by: row.source,
        when: row.state_line,
        proof: row.evidence.map(({ label }) => label).join(" · "),
        spaceId: goal.spaceId,
        href: row.evidence[0]?.url ?? undefined,
        claim:
          row.state === "claimed_pass"
            ? `${row.source} says it passes · ${row.state_line}`
            : undefined,
      })),
      effect: preview.effects.join(" · "),
      spend: preview.spend.join(" · "),
    },
  };
}

function currentRequest(
  session: StorySession,

  request: Request,
): Request | undefined {
  const { target } = request;
  if (
    request.goalAction === "ownership" &&
    !savedSpaceRequest(session, request)
  ) {
    const goal = currentRequestGoal(session, request, world.me.name, false);
    const offer =
      goal && membersOf(session, target.spaceId).state?.pendingGoals[goal.key];
    if (
      !goal ||
      goal.finished ||
      goal.id !== target.objectId ||
      !request.recordId ||
      offer?.recordId !== request.recordId ||
      offer.lead !== request.askerId ||
      offer.offeredTo !== request.assignedToId
    )
      return;
  }
  if (target.spaceId !== "research" || target.section !== "goals")
    return request;
  const outcome = savedSpaceRequest(session, request);
  if (outcome)
    return outcome.actorId
      ? {
          ...request,
          assignedTo: outcome.actor ?? request.assignedTo,
          assignedToId: outcome.actorId,
        }
      : request;
  const goal = currentRequestGoal(session, request, world.me.name, false);
  if (!goal || goal.finished) return;
  if (request.goalAction === "confirm") {
    const basis = goalConfirmationRecord(goal);
    if (!basis || !matchesGoalConfirmation(request, goal)) return;
    return confirmationInventoryRequest(request, goal, basis);
  }
  if (
    request.kind === "Question" &&
    !request.person &&
    (request.askerId
      ? goal.agent?.id !== request.askerId
      : goal.agent?.name !== request.asker)
  )
    return;
  return {
    ...request,
    target: { ...target, title: goal.title },
    assignedTo: goal.owner,
    assignedToId: goal.ownerId,
  };
}

function sessionRequestInventory(session: StorySession) {
  const rooms = world.spaces.map(({ id }) => id);
  if (session.partnerMembers.state) rooms.push(partnerSpace.id);
  const tasks = rooms.flatMap((space) => roomTaskRecords(session, space));
  const raw = requestInventory(tasks, session.populationScene);
  const items = raw.flatMap(({ request, queueId }) => {
    const record = currentRequest(session, request);
    return record ? [{ request: record, queueId }] : [];
  });
  const template = raw.find(({ request }) => request.goalAction === "confirm");
  if (template) {
    const seenIds = new Set(
      items.map(({ request }) => request.targetRequestId ?? request.id),
    );
    const addConfirmation = (goal: GoalListGoal) => {
      const basis = !goal.finished ? goalConfirmationRecord(goal) : undefined;
      if (!basis || seenIds.has(basis.request.id)) return;
      const replacement = confirmationInventoryRequest(
        template.request,
        goal,
        basis,
      );
      if (savedSpaceRequest(session, replacement)) return;
      seenIds.add(basis.request.id);
      items.push({ request: replacement, queueId: replacement.id });
    };
    const researchGoal = currentRequestGoal(
      session,
      template.request,
      world.me.name,
      false,
      "elena",
    );
    if (researchGoal) addConfirmation(researchGoal);
    for (const space of rooms) {
      const members = membersOf(session, space);
      const collection = members.findings.collection(space);
      for (const item of collection?.goals ?? []) {
        const current = members.findings.read(item);
        if (current) addConfirmation(current);
      }
      for (const item of members.findings.savedGoals(space)) {
        addConfirmation(item);
      }
    }
  }
  return items;
}

export function spaceWaitingRequests(
  session: StorySession,

  space = "crew",
  question?: Request,
) {
  return sessionRequestInventory(session)
    .map(({ request }) => request)
    .filter((request) => request.target.spaceId === space)
    .map((request) => (question?.id === request.id ? question : request))
    .filter((request) => !savedSpaceRequest(session, request))
    .sort((a, b) => b.minutes - a.minutes);
}

function taskOutlineQuestions(
  session: StorySession,

  scene: TaskLiveScene,
  {
    space,
    reader,
    reason,
    addressedRequest,
  }: {
    space: string;
    reader: TaskAuthority;
    reason?: string;
    addressedRequest?: string;
  },
) {
  const effects = membersOf(session, space).state;
  const connections = spaceRequestConnections(session, space, effects);
  const sceneQuestions = new Map(
    scene.requests.map((question) => [question.id, question]),
  );
  const questions = new Map<string, TaskLiveScene["requests"][number]>();
  const records = new Map<string, MemberAnswer>();
  let selected: string | undefined;
  for (const { request } of sessionRequestInventory(session)) {
    if (!isTaskOutlineRequest(request, space, scene.key)) continue;
    const id = request.targetRequestId ?? request.id;
    const saved = savedSpaceRequest(session, request, effects);
    const answer = memberAnswerForRequest(effects, request);
    if (saved && (saved.verb !== "Answered" || !answer)) continue;
    if (answer && (answer.due === undefined || answer.actorId === reader.id))
      records.set(id, {
        ...answer,
        id,
        taskId: request.target.objectId ?? scene.id,
        spaceId: scene.spaceId,
      });
    const existing = sceneQuestions.get(id);
    const assignment = spaceAssignment(session, request, reader.name, effects);
    if (!saved && !currentRequestPending(request, assignment)) continue;
    const answerer = assignment.assigned;
    const chat = {
      request,
      recipientId: assignment.assignedId,
      askerId: request.askerId,
      connections,
      authoringAgents: assignment.task?.agentId
        ? [assignment.task.agentId]
        : undefined,
    };
    questions.set(id, {
      id,
      recordId: request.recordId,
      kind: "question",
      taskId: scene.id,
      taskRecordId: request.target.objectId,
      spaceId: scene.spaceId,
      version: request.submittedVersion ?? existing?.version ?? 1,
      title: request.question,
      short:
        existing?.title === request.question
          ? existing.short
          : request.question,
      asker: request.asker,
      answerer,
      age: request.age,
      why: existing?.why ?? reason ?? request.question,
      meanwhile: request.meanwhile ?? existing?.meanwhile ?? "",
      fallback: existing?.fallback,
      answererId: assignment.assignedId,
      chat: !saved && Boolean(sampleRequestChat(chat)),
      chatHint:
        !saved && reader.writable
          ? sampleRequestChatHint({ ...chat, readerId: reader.id })
          : undefined,
      options: request.options ?? [],
    });
    if (!saved && id === addressedRequest) selected = id;
  }
  return {
    requests: [...questions.values()],
    selected,
    records: Object.fromEntries(records),
  };
}

export function personalRequestQueue(
  session: StorySession,

  name: string,
  signedIn?: SignedInStoryReader,
) {
  const actor = [world.me, ...world.people].find(
    (actor) => actor.name === name,
  );
  const actorId =
    signedIn?.access.id ??
    (actor && "id" in actor
      ? actor.id
      : name === world.me.name
        ? "elena"
        : undefined);
  const inventory = sessionRequestInventory(session);
  const requests = inventory.flatMap((record) => {
    const { request } = record;
    const space = request.target.spaceId;
    if (
      signedIn &&
      !signedIn.fixture &&
      ![...world.people].some(({ id }) => id === signedIn.access.id) &&
      !request.assignedTo &&
      !request.who
    )
      return [];
    const assignment = spaceAssignment(session, request, name);
    if (
      !(signedIn
        ? mayReadSignedInSpace(session, space, signedIn)
        : actorId && mayReadSpace(session, space, actorId)) ||
      (assignment.assignedId
        ? assignment.assignedId !== actorId
        : assignment.assigned !== name)
    )
      return [];
    return [queuedRequest(record, name)];
  });
  const outcomes = Object.fromEntries(
    requests.map((request) => [
      request.id,
      savedSpaceRequest(session, request),
    ]),
  );
  return {
    inventory,
    requests,
    outcomes,
    pending: requests.filter(({ id }) => !outcomes[id]),
  };
}

type SessionRequest = ReturnType<typeof sessionRequestInventory>[number];

function queuedRequest(
  { request, queueId }: SessionRequest,
  assignedTo: string,
): Request {
  return {
    ...request,
    ...(queueId !== request.id && { targetRequestId: request.id, id: queueId }),
    assignedTo,
  };
}

function linkedRequestAssignments(
  session: StorySession,
  inventory: readonly SessionRequest[],
  reader: StoryReader,
  openedId: string | undefined,
  scope: string | null,
) {
  const visible = inventory.filter(
    ({ request: { target } }) =>
      (scope === null || scope === target.spaceId) &&
      (reader.signedIn
        ? mayReadSignedInSpace(session, target.spaceId, reader.signedIn)
        : mayReadSpace(session, target.spaceId, reader.access.id)),
  );
  const addressed = visible.find(({ queueId }) => queueId === openedId);
  const history: ReturnType<typeof requestActivity>[] = [];

  function authority(record: SessionRequest, state?: MemberState) {
    const request = record.request;
    const space = request.target.spaceId;
    const current = spaceAssignment(
      session,
      request,
      reader.viewer.name,
      state,
    );
    const { access, actor, rows, writable } = requestReaderAccess(
      session,
      space,
      reader,
      reader.access,
      state,
    );
    const own = current.assigned === reader.viewer.name;
    const lead = access.role === "Owner" || access.role === "Admin";
    const outcome = savedSpaceRequest(session, request, state);
    const goal =
      request.target.href &&
      request.target.section === "goals" &&
      request.kind === "Approval"
        ? addressedGoal(request.target.href, false, reader.viewer.name)
        : undefined;
    const namedGate = goal && goal.request?.id === current.localId && goal.gate;
    const answered = memberAnswerForRequest(state, request);
    const open =
      !outcome &&
      !(answered && answered.due === undefined) &&
      currentRequestPending(request, current);
    const eligible =
      writable && open && (own || lead) && !namedGate
        ? eligibleRequestRecipients(
            request,
            rows,
            current.assigned,
            request.askerSponsor ?? current.task?.sponsor,
          )
        : [];
    const transfer: RequestTransfer | undefined = eligible.length
      ? own
        ? { intent: "hand-off", eligible: eligible.map(({ name }) => name) }
        : {
            intent: "reassign",
            assignedTo: current.assigned,
            eligible: eligible.map(({ name }) => name),
          }
      : undefined;
    return {
      ...current,
      actor,
      own,
      writable,
      lead,
      outcome,
      canAcknowledge: own && open && writable,
      eligible,
      transfer,
    };
  }

  const assignments = Object.fromEntries(
    visible.flatMap((record) => {
      const state = membersOf(session, record.request.target.spaceId).state;
      const {
        assigned,
        assignmentKey,
        own,
        outcome,
        prior,
        transfer,
        canAcknowledge,
      } = authority(record, state);
      const former =
        !own &&
        state?.previousRequestRecipients?.[assignmentKey]?.includes(
          reader.access.id,
        );
      if (former) {
        const activity = requestActivity(
          queuedRequest(record, assigned),
          outcome,
        );
        history.push(
          outcome
            ? activity
            : {
                ...activity,
                waiting: undefined,
                state: `Waiting on ${assigned}`,
              },
        );
      }
      if (!own && record !== addressed && !former) return [];
      return [
        [
          record.queueId,
          { transfer, canAcknowledge, note: prior && assignmentWords(prior) },
        ],
      ];
    }),
  );

  let addressedActivity: ReturnType<typeof requestActivity> | undefined;
  if (addressed) {
    const state = membersOf(session, addressed.request.target.spaceId).state;
    const { assigned, own, writable, lead, outcome } = authority(
      addressed,
      state,
    );
    if (!own && writable && lead && !outcome) {
      addressedActivity = {
        ...requestActivity(queuedRequest(addressed, assigned)),
        waiting: undefined,
        state: `Waiting on ${assigned}`,
      };
    }
  }

  return {
    addressed: addressedActivity,
    history,
    assignments,
    assign: (id: string, name: string, reason: string) => {
      const record = visible.find(({ queueId }) => queueId === id);
      const displayed = assignments[id]?.transfer;
      const words = reason.trim();
      if (!record || !displayed?.eligible.includes(name) || !words) return;
      const space = record.request.target.spaceId;
      const members = membersOf(session, space);
      const assignmentAtOpen = spaceAssignment(
        session,
        record.request,
        reader.viewer.name,
      );
      members.update((previous) => {
        const state =
          previous ?? initialMemberState("menu-members", undefined, space);
        const {
          actor,
          assigned,
          assignedId,
          assignmentKey,
          task,
          crew,
          eligible,
          transfer,
        } = authority(record, state);
        const recipient = eligible.find((row) => row.name === name);
        if (
          !actor ||
          !recipient ||
          assignedId !== assignmentAtOpen.assignedId ||
          assigned !== assignmentAtOpen.assigned ||
          transfer?.intent !== displayed.intent
        )
          return previous;
        const assignment = {
          intent: transfer.intent,
          from: assigned,
          to: recipient.name,
          actor: actor.name,
          reason: words,
        };
        const write = {
          id: recipient.id,
          name: recipient.name,
          reason: words,
          assignment,
        };
        return {
          ...state,
          ...(assignedId && {
            previousRequestRecipients: {
              ...state.previousRequestRecipients,
              [assignmentKey]: [
                ...new Set([
                  ...(state.previousRequestRecipients?.[assignmentKey] ?? []),
                  assignedId,
                ]),
              ],
            },
          }),
          ...(crew
            ? {
                crewRequests: {
                  ...state.crewRequests,
                  transfers: {
                    ...state.crewRequests.transfers,
                    [crew.id]: { ...write, from: assigned },
                  },
                },
              }
            : task
              ? {
                  passedRequests: {
                    ...state.passedRequests,
                    [assignmentKey]: { ...write, taskKey: task.key },
                  },
                }
              : {
                  goalRequestTransfers: {
                    ...state.goalRequestTransfers,
                    [assignmentKey]: write,
                  },
                }),
        };
      });
    },
  };
}

export function settingsSpaceContext(space: SpaceData): SpaceStoryContext {
  return {
    name: space.name,
    slug: space.slug,
    about: space.about,
    archived: space.archived,
    archive: space.archive,
    deleted: space.deleted,
    connectedAgents: space.connected,
    icon: space.icon,
    color: space.color,
    formerSlugs: space.formerSlugs,
  };
}

export type SignedInStoryReader = {
  viewer: ReturnType<typeof spaceStoryViewer>;
  access: SpaceAccess;
  organizationRole?: (typeof world.members)[number]["role"];
  personal: string;
  authMethod?: "password" | "google" | "github";
  fixture?: boolean;
  fixtureSpace?: string;
};
const RoutedFrame = createContext<
  | (ReturnType<typeof currentSpaceFrame> &
      Pick<
        AppFrameProps,
        | "accountLinks"
        | "section"
        | "spaceId"
        | "viewer"
        | "released"
        | "restrictedTo"
      > &
      Partial<Pick<AppFrameProps, "namespace" | "searchGroups" | "appearance">>)
  | undefined
>(undefined);

export function useRoutedSpaceFrame() {
  return useContext(RoutedFrame);
}

export function ReassignRequestStory({
  phone,
  readerId,
}: {
  phone: boolean;
  readerId: string;
}) {
  const session = useSpaceStorySession([]);
  const [href, navigate] = useSpaceStoryNavigation();
  const actor = rosterFixtures("lead", "crew").find(
    ({ id }) => id === readerId,
  );
  const viewer = framePerson(readerId);
  if (!actor || !viewer) return null;
  const initial = routePath("inbox") + `?request=${crewLaunchQuestionId}`;
  return (
    <RoutedReader.Provider
      value={{
        viewer,
        access: { id: actor.id, role: actor.role, availability: "ready" },
        writable: actor.role !== "Viewer",
        namespaceHeld: false,
        spaceId: "crew",
      }}
    >
      <SpaceStoryDestination
        href={href ?? initial}
        phone={phone}

        session={session}
        navigate={navigate}
        onBack={() => {
          navigate(initial);
        }}
      />
    </RoutedReader.Provider>
  );
}

let defaultCatalog: Catalog | undefined;

function taskCatalog(session: StorySession, space: string) {
  if (space === "crew")
    return (
      session.catalog ??
      (defaultCatalog ??= fileCatalog("default", world.me.name))
    );
}

function taskResultFiles(
  catalog: Catalog | undefined,
  spaceSlug: string,
  key: string,
  version?: number,
): readonly TaskFile[] | undefined {
  if (
    !catalog ||
    version === undefined ||
    !Object.values(catalog.versions).some(({ record }) => record.task === key)
  )
    return;
  const documentById = new Map(
    fileFixtures("default").map((file) => [file.id, file]),
  );
  return Object.values(catalog.versions).flatMap(
    ({ record, versions, details }): TaskFile[] => {
      if ((record.parent ?? record.task) !== key) return [];
      const supporting =
        record.parent !== undefined || record.role === "supporting";
      const picked = versions.find((copy) =>
        supporting
          ? copy.number === (record.submittedVersion ?? record.version)
          : copy.result === version && copy.restoredFrom === undefined,
      );
      if (!picked) return [];
      const newer =
        !supporting &&
        record.kind !== "link" &&
        !details?.removed &&
        versions.find(
          ({ number, deleted }) =>
            number === record.version && number > picked.number && !deleted,
        );
      const fixture: FileViewRecord | undefined = documentById.get(record.id);
      const kept =
        fixture?.filename === record.filename &&
        fixture.task?.key === record.task
          ? fixture
          : undefined;
      const tombstone = picked.deleted && tombstoneWords(picked.deleted);
      return [
        {
          id: record.id,
          spaceId: "crew",
          taskId: record.task,
          title: record.title,
          filename: record.filename,
          kind: record.kind,
          group: supporting
            ? "support"
            : record.kind === "link"
              ? "links"
              : "review",
          version: picked.number,
          newerCopy: newer
            ? {
                number: newer.number,
                href:
                  routePath("file", {
                    namespace: world.org.slug,
                    space: spaceSlug,
                    path: `${record.task}/${record.filename}`,
                  }) +
                  "?v=" +
                  String(newer.number),
              }
            : undefined,
          summary:
            tombstone ?? picked.source ?? record.description ?? record.title,
          document: tombstone ? undefined : kept?.document,
          download:
            picked.source && !tombstone ? { text: picked.source } : undefined,
          preview: tombstone ? "none" : record.preview,
          tombstone,
          live: record.kind === "link",
          ...(record.host &&
            !tombstone && {
              host: record.host,
              url: `https://${record.host}/${record.id}`,
            }),
        },
      ];
    },
  );
}

function storyAccess(state: string, writable: boolean): SpaceAccess {
  const profile = spaceStoryViewer(state);
  const member = [world.me, ...world.people].find(
    ({ name }) => name === profile.name,
  );
  return {
    id:
      (member && "id" in member ? member.id : undefined) ??
      (state.endsWith("viewer") ? "dana" : "elena"),
    role: state.endsWith("viewer")
      ? "Viewer"
      : state === "contributor"
        ? "Contributor"
        : state === "admin" || state === "near-limit-admin"
          ? "Admin"
          : "Owner",
    availability: writable ? "ready" : "read-only",
  };
}

export const historicalSpaceSlugs: Readonly<Record<string, string>> = {
  "crew-launch": "crew",
  "customer-research": "research",
  "ops-support": "ops",
};

export function storySpaceAttachments(
  session: StorySession,
  space: string,
  reader: string,
) {
  return Object.values(session.addressedFileSession(reader).records).filter(
    (file): file is FileViewRecord =>
      Boolean(
        file?.attached &&
        !file.removed &&
        file.versions.some(({ deleted }) => !deleted) &&
        currentStoryKnowledgeFile(session, space, reader, file.href),
      ),
  );
}

function storySpaceFiles(
  session: StorySession,
  space: { id: string; href: string },
  reader: string,
  task?: string,
) {
  const files = world.files.flatMap((file) =>
    file.space === space.id &&
    (!task || file.directory === `files/${task}`) &&
    (file.directory.startsWith("files/") ||
      (file.directory.startsWith("knowledge/") &&
        currentStoryKnowledgeFile(
          session,
          space.id,
          reader,
          sampleFileAddress(file),
        )))
      ? [
          addressedSampleFile(
            file,

            space.href +
              sampleFileAddress(file).slice(
                routePath("space", {
                  namespace: world.org.slug,
                  space: space.id,
                }).length,
              ),
          ),
        ]
      : [],
  );
  const inventory = new Map(files.map((file) => [file.href, file]));
  const registered = session.addressedFileSession(reader).records;
  for (const [href] of inventory) {
    const current = registered[href];
    if (
      current &&
      (current.removed || current.versions.every(({ deleted }) => deleted))
    ) {
      inventory.delete(href);
    }
  }
  for (const file of storySpaceAttachments(session, space.id, reader)) {
    if (!task || file.task?.key === task) inventory.set(file.href, file);
  }
  return [...inventory.values()];
}

type SpaceStoryDestinationProps = {
  href: string;
  phone: boolean;
  released?: ReadonlySet<string>;
  restrictedTo?: readonly string[] | null;
  onBack: () => void;
  navigate: (href: string, replace?: boolean) => void;
  readOnly?: boolean;
  session: StorySession;
  spaceContext?: SpaceStoryContext;
  readerState?: string;
  signedIn?: SignedInStoryReader;
};

type VisitOpening = Pick<
  SpaceStoryDestinationProps,
  "phone" | "released" | "restrictedTo"
> & {
  reader?: Omit<SignedInStoryReader, "organizationRole">;
};

export function SpaceStoryDestination({
  retainedOwner,
  retainedNamespace,
  href: nativeHref,
  ...props
}: Omit<SpaceStoryDestinationProps, "href"> &
  (
    | { href: string; retainedOwner?: never; retainedNamespace?: never }
    | { retainedOwner: string; retainedNamespace?: string; href?: string }
  )) {
  const localOwner = useId();
  const owner = retainedOwner ?? localOwner;
  const visits = useStoryVisits(owner);
  const [openings, setOpenings] = useState<
    Readonly<Record<string, VisitOpening>>
  >({});
  const rootNavigate = useContext(SampleRouteRoot) ?? props.navigate;
  const inheritedScope = useContext(SampleRouteScope);
  const scope = intersectSampleRouteScope(inheritedScope, props);
  const reader = useSpaceStoryReader();
  const origin = {
    session: props.session,
    signedIn: props.signedIn ?? reader?.signedIn,
    access:
      reader?.access ?? storyAccess(props.readerState ?? "default", false),
  };
  const initial = admittedSampleDestination(nativeHref, scope, origin);
  const admittedVisits = visits.flatMap(({ id, href, scope: openingScope }) => {
    const opening = openings[id];
    const visitScope = intersectSampleRouteScope(scope, openingScope);
    const target = admittedSampleDestination(href, visitScope, {
      ...origin,
      signedIn: origin.signedIn ?? opening?.reader,
    });
    return target ? [{ id, opening, openingScope, visitScope, target }] : [];
  });
  const latestVisit = admittedVisits.at(-1)?.id;

  function retain(href: string, opening: VisitOpening) {
    const target = admittedSampleDestination(
      href,
      intersectSampleRouteScope(scope, opening),
      { ...origin, signedIn: origin.signedIn ?? opening.reader },
    );
    if (!target) return;
    changeStoryVisit(
      owner,
      target.href,
      {
        retain: true,
        scope: {
          released: opening.released,
          restrictedTo: opening.restrictedTo,
        },
      },
      (id) => {
        setOpenings((current) => ({ ...current, [id]: opening }));
      },
    );
  }

  return (
    <StoryPinRegion pins={props.session.pins}>
      <SpaceStorySession.Provider value={props.session}>
        <SampleRouteRoot.Provider value={rootNavigate}>
          {initial && (
            <Activity mode={latestVisit ? "hidden" : "visible"}>
              <SpaceStoryRouteBody
                {...props}
                {...scope}
                href={inDestinationNamespace(
                  initial.canonical,
                  retainedNamespace,
                )}
                retain={retain}
              />
            </Activity>
          )}
          {admittedVisits.map(
            ({ id, opening, openingScope, visitScope, target }) => {
              const visitHref = inDestinationNamespace(
                target.canonical,
                opening ? undefined : retainedNamespace,
              );
              return (
                <Activity
                  key={id}
                  mode={id === latestVisit ? "visible" : "hidden"}
                >
                  <SpaceStoryRouteBody
                    {...props}
                    {...visitScope}
                    href={visitHref}
                    phone={opening?.phone ?? props.phone}
                    signedIn={props.signedIn ?? opening?.reader}
                    navigate={(next, replace) => {
                      const address = admittedSampleDestination(
                        next,
                        visitScope,
                        {
                          ...origin,
                          signedIn: origin.signedIn ?? opening?.reader,
                        },
                      );
                      if (address) {
                        changeStoryVisit(owner, address.href, {
                          retain: false,
                          replace,
                          scope: openingScope,
                        });
                      }
                    }}
                    onBack={() => {
                      history.back();
                    }}
                    retain={retain}
                    searchVisit
                  />
                </Activity>
              );
            },
          )}
        </SampleRouteRoot.Provider>
      </SpaceStorySession.Provider>
    </StoryPinRegion>
  );
}

function SpaceStoryRouteBody({
  href,
  phone,
  released,
  restrictedTo,
  onBack,
  navigate: navigateStory,
  readOnly = false,
  session,
  spaceContext: suppliedSpace,
  readerState = "default",
  signedIn: suppliedSignedIn,
  searchVisit = false,
  retain,
}: SpaceStoryDestinationProps & {
  released: ReadonlySet<string>;
  searchVisit?: boolean;
  retain: (href: string, opening: VisitOpening) => void;
}) {
  const webBase = useContext(FrameWebBase);
  const routeScope = { released, restrictedTo };
  const url = new URL(href, location.origin);
  const [, org, slug = "", section, id, subview, ...tail] = url.pathname
    .replace(/\/$/u, "")
    .split("/");
  const priorSlug = historicalSpaceSlugs[slug];
  const canonicalSlug = priorSlug ?? slug;
  const edited =
    suppliedSpace ??
    (session.settings && settingsSpaceContext(session.settings));
  const spaceContext =
    org === world.org.slug &&
    edited &&
    (canonicalSlug === "crew" ||
      slug === edited.slug ||
      edited.formerSlugs?.includes(slug))
      ? edited
      : undefined;
  const space = spaceContext ? "crew" : canonicalSlug;
  const canonicalAddress =
    org === "rowanfield" && slug !== space && space
      ? href.replace(
          routePath("space", { namespace: world.org.slug, space: slug }),
          routePath("space", { namespace: world.org.slug, space }),
        )
      : href;
  const canonicalPath = new URL(canonicalAddress, location.origin).pathname;
  const linked = membersOf(session, space).findings;
  const inheritedReader = useSpaceStoryReader();
  const suppliedReader = suppliedSignedIn ?? inheritedReader?.signedIn;
  const signedIn =
    suppliedReader && currentStoryReader(session, suppliedReader);
  const ownsAppearance = Boolean(signedIn);
  useStoryAppearanceEffects(
    ownsAppearance && signedIn ? storyAppearance(session, signedIn) : undefined,
  );
  const mayWrite =
    !readOnly &&
    !spaceContext?.archived &&
    !readerState.endsWith("viewer") &&
    (!signedIn?.fixture || signedIn.access.availability === "ready") &&
    (!inheritedReader || !inheritedReader.namespaceHeld);
  const namespaceHeld =
    inheritedReader?.namespaceHeld || readerState.startsWith("read-only");
  const noticeState =
    readerState === "offline"
      ? "offline"
      : namespaceHeld
        ? "read-only"
        : "default";
  const viewer =
    signedIn?.viewer ??
    inheritedReader?.viewer ??
    spaceStoryViewer(readerState);
  const organizationRole = signedIn?.organizationRole;
  const changedReader = signedIn && signedIn.access.id !== world.me.personal;
  const {
    inventory: inboxInventory,
    requests: inbox,
    outcomes: inboxOutcomes,
    pending,
  } = personalRequestQueue(session, viewer.name, signedIn);
  const scopeMembers = membersOf(session, space);
  const memberEffects = scopeMembers.state;
  const memberResults =
    space === "crew"
      ? crewTaskResultHistory(memberEffects?.results)
      : memberEffects?.results;
  const inheritedAccess =
    signedIn?.access ??
    inheritedReader?.access ??
    storyAccess(readerState, mayWrite);
  function accessInSpace(id: string) {
    if (signedIn) return signedInSpaceAccess(session, id, signedIn);
    const members = membersOf(session, id);
    const role =
      members === session.members
        ? inheritedAccess.role
        : (rosterFixtures("default", id).find(
            (row) => row.id === inheritedAccess.id,
          )?.role ?? "Viewer");
    return currentSpaceAccess({ ...inheritedAccess, role }, members);
  }
  const access = accessInSpace(space) ?? inheritedAccess;
  const writable = mayWrite && contentWritable(access);
  const reader: TaskAuthority = {
    id: access.id,
    name: viewer.name,
    role: access.role,
    writable,
  };
  const last = storyHistory()?.lastSpace;
  const [, , lastSlug, lastSection] =
    last?.split(/[?#]/u, 1)[0]?.split("/") ?? [];
  const baseFrame = { ...sharedFrame, released, restrictedTo };
  const frame = {
    ...(signedIn
      ? signedInStoryFrame(
          session,
          baseFrame,
          signedIn,
          edited,
          !mayWrite || namespaceHeld,
          pending,
        )
      : currentSpaceFrame(session, baseFrame, edited, viewer.name)),
    viewer,
  };
  const searchGroups =
    signedIn && signedInSearchGroups(session, frame.spaces, signedIn);
  function canOpenSpace(id: string) {
    return signedIn
      ? mayReadSignedInSpace(session, id, signedIn)
      : mayReadSpace(session, id, access.id);
  }
  function pinAuthority(id: string): TaskAuthority | undefined {
    if (pinNamespace !== world.org.slug || !canOpenSpace(id)) return;
    const target = accessInSpace(id);
    if (!target) return;
    return {
      name: viewer.name,
      role: target.role,
      writable:
        id === space
          ? writable
          : !namespaceHeld &&
            !(id === "crew" && edited?.archived) &&
            contentWritable(target),
    };
  }
  function joinRoutedSpace(spaceId: string, role: SpaceAccess["role"]) {
    if (!signedIn) return;
    membersOf(session, spaceId).update((prior) => {
      const state = prior ?? initialMemberState("default", undefined, spaceId);
      const existing = state.rows.find(({ id }) => id === signedIn.access.id);
      return {
        ...state,
        changedRoles: new Set(state.changedRoles).add(signedIn.access.id),
        rows: existing
          ? state.rows.map((row) =>
              row === existing ? { ...row, role, left: undefined } : row,
            )
          : [
              ...state.rows,
              {
                id: signedIn.access.id,
                name: viewer.name,
                joined: "Today",
                role,
                tasks: [],
                agents: [],
              },
            ],
      };
    });
  }
  const restoredSpace = frame.spaces.find(
    ({ id, href }) =>
      (lastSlug === id || href.split("/").at(-1) === lastSlug) &&
      canOpenSpace(id),
  );
  const namespace = url.searchParams.get("namespace");
  const personalId = signedIn?.personal ?? world.me.personal;
  const ownerNamespaceId = personalNamespaceId(
    signedIn?.access.id ?? defaultPersonalOwnerId,
  );
  const hasPersonalAccount = Boolean(signedIn || viewer.name === world.me.name);
  const personalHref = routePath("namespace", { namespace: personalId });
  const hasPersonalLanding =
    hasPersonalAccount && url.pathname === personalHref;
  const personalRecord = session.personalSettings;
  const hasPersonalSpace =
    org === personalId &&
    session.personalNamespace.id === ownerNamespaceId &&
    session.personalHolder.id === inheritedAccess.id &&
    hasPersonalAccount &&
    personalRecord !== undefined &&
    (slug === personalRecord.slug || personalRecord.formerSlugs.includes(slug));
  const personal =
    hasPersonalLanding || hasPersonalSpace || namespace === personalId;
  const ownSpace =
    personal && session.personalNamespace.id === ownerNamespaceId
      ? currentPersonalSpace(session)
      : undefined;
  const personalSpaces = ownSpace?.listed ? [ownSpace.space] : [];
  const namespaceScope = personal ? personalId : undefined;
  const pinNamespace = namespaceScope ?? world.org.slug;
  function navigate(href: string, replace?: boolean) {
    const nextRoute = sampleNavigationAddress(webBase, href, routeScope);
    if (!nextRoute || !isSampleDestination(nextRoute.id)) return;
    let target = nextRoute.href;
    if (namespaceScope && target.startsWith("/") && !target.startsWith("//")) {
      const next = new URL(target, url);
      const [, area = ""] = next.pathname.split("/");
      if (
        ["", "home", "inbox", "feed", "agents", "settings"].includes(area) &&
        !next.searchParams.has("namespace")
      ) {
        next.searchParams.set("namespace", namespaceScope);
        target = next.pathname + next.search + next.hash;
      }
    }
    navigateStory(target, replace);
  }
  const namespaceAccount = personal
    ? ownSpace
      ? session.personalNamespace
      : {
          id: ownerNamespaceId,
          name: personalId,
          initial: viewer.initial,
          href: personalHref,
        }
    : sharedFrame.namespace;
  const namespaceQuery = namespaceScope
    ? "?namespace=" + encodeURIComponent(namespaceScope)
    : "";
  const personalLinks = {
    ...personalSettingsLinks,
    settings: personalSettingsLinks.settings + namespaceQuery,
    profile: personalSettingsLinks.profile + namespaceQuery,
    notifications: personalSettingsLinks.notifications + namespaceQuery,
    home: personalSettingsLinks.home + namespaceQuery,
    inbox: personalSettingsLinks.inbox + namespaceQuery,
    feed: personalSettingsLinks.feed + namespaceQuery,
    agents: personalSettingsLinks.agents + namespaceQuery,
  };
  const orgSettings = url.pathname === rowanfieldSettingsLinks.settings;
  const settingsRoute = matchRoute(url.pathname);
  const orgMember =
    settingsRoute?.id === "member" &&
    settingsRoute.params.namespace === world.org.slug
      ? settingsRoute.params.username
      : undefined;
  const orgMembers =
    url.pathname === rowanfieldSettingsLinks.members || !!orgMember;
  const preferredSection = lastSection === "activity" ? "feed" : lastSection;
  const sectionName = (
    [
      "overview",
      "goals",
      "tasks",
      "knowledge",
      "files",
      "feed",
      "members",
      "settings",
    ] as const
  ).find((candidate) => candidate === preferredSection);

  const personalFrame = {
    ...frame,
    released,
    restrictedTo,
    viewer,
    appearance: signedIn && storyFrameAppearance(session, signedIn),
    namespace: namespaceAccount,
    spaces: personal ? personalSpaces : frame.spaces,
    searchGroups: personal ? [] : (searchGroups ?? frame.searchGroups),
    counts: personal ? sampleCounts(0, personalSpaces) : frame.counts,
    spaceId: personal
      ? hasPersonalSpace
        ? ownSpace?.space.id
        : undefined
      : restoredSpace?.id,
    section: personal ? undefined : sectionName,
    accountLinks: { personal: personalLinks },
  };
  const meIndex = url.pathname === personalSettingsLinks.settings;
  const profile = url.pathname === personalSettingsLinks.profile;
  const notifications = url.pathname === personalSettingsLinks.notifications;
  const accountVisitKey = `${signedIn?.access.id ?? ""}:${href}`;
  const AccountSection = accountSections[url.pathname];
  const settingsDestination =
    meIndex ||
    profile ||
    notifications ||
    AccountSection ||
    orgSettings ||
    orgMembers;
  const signIn = url.pathname === routePath("sign_in");
  const partner = space === partnerSpace.id && !!session.partnerMembers.state;
  const worldOverview = space === "ops" || space === "research";
  const knownSpace = partner || world.spaces.some((item) => item.id === space);
  const routeSpace =
    frame.spaces.find(({ id }) => id === space) ??
    baseFrame.spaces.find(({ id }) => id === space);
  const knowledgeKey = `${access.id}:${space}`;
  const addressedFiles = session.addressedFileSession(access.id);
  const registeredAttachment =
    org === world.org.slug && routeSpace && section === "files" && id
      ? (addressedFiles.records[url.pathname] ??
        addressedFiles.records[canonicalPath] ??
        addressedFiles.records[
          routeSpace.href + canonicalPath.slice(`/${org}/${space}`.length)
        ])
      : undefined;
  const knowledgeRoot =
    org === world.org.slug && routeSpace && section === "knowledge"
      ? (session.readKnowledge(knowledgeKey) ?? spaceKnowledgeRoot(space))
      : undefined;
  const worldFile =
    org === world.org.slug && routeSpace
      ? world.files.find(
          (file) =>
            file.space === space &&
            sampleFileAddress(file) === canonicalPath &&
            (section !== "knowledge" ||
              (knowledgeRoot && hasSpaceKnowledgeFile(knowledgeRoot, file))),
        )
      : undefined;
  const goalRoute = matchRoute(canonicalPath);
  const goalRoutes: readonly RouteId[] = [
    "goal",
    "goal_history",
    "goal_live",
    "goal_check_file",
  ];
  const goalHref =
    goalRoute &&
    goalRoutes.includes(goalRoute.id) &&
    goalRoute.params.namespace === world.org.slug &&
    goalRoute.params.space === space &&
    goalRoute.params.key
      ? routePath("goal", {
          namespace: world.org.slug,
          space,
          key: goalRoute.params.key,
        })
      : undefined;
  const goalSource =
    goalHref && goalRoute?.params.key && canOpenSpace(space)
      ? (scopeMembers.findings
          .collection(space)
          ?.goals.find(({ key }) => key === goalRoute.params.key) ??
        addressedGoal(
          goalHref,
          writable,
          reader.name,
          session.populationScene === "goal-achieved"
            ? "goal-achieved"
            : undefined,
          access.id,
        ))
      : undefined;
  const savedGoal = linked.read(goalSource);
  const projectedGoal =
    savedGoal &&
    goalAfterMemberChange(savedGoal, memberEffects, reader.name, access.id);
  const storedGoal =
    projectedGoal && space === "crew"
      ? goalWithCrewPayment(projectedGoal, access, memberEffects?.crewRequests)
      : projectedGoal;
  const goal =
    storedGoal &&
    goalForReader(
      {
        ...storedGoal,
        mayCheck: writable,
        checks: storedGoal.checks.map((check) => ({
          ...check,
          canCheck:
            writable &&
            !storedGoal.finished &&
            storedGoal.health !== "Proposed" &&
            check.canCheck !== false,
        })),
      },
      access.id,
    );
  const catalog = currentFileRecords(session);
  const roomTasks = knownSpace ? roomTaskRecords(session, space, reader) : [];
  const task = spaceTaskAt(canonicalAddress, reader, catalog, roomTasks);
  const resultCatalog =
    section === "tasks" && mayReadSpace(session, space, access.id)
      ? taskCatalog(session, space)
      : undefined;
  const visit = session.evidenceOrigin;
  const origin = visit?.from === href ? visit.selection : undefined;
  const back =
    !searchVisit && (visit?.to === href || storyHistory()?.backToStoryEntry)
      ? () => {
          history.back();
        }
      : onBack;
  function openTaskFrom(to: string, selection: EvidenceOrigin["selection"]) {
    session.setEvidenceOrigin({ from: href, to, selection });
    navigate(to);
  }
  function evidenceFor(record: SpaceTask): TaskEvidence | undefined {
    const href = submittedTaskHref(record);
    if (!href) return;
    const files = taskResultFiles(
      resultCatalog,
      spaceContext?.slug ?? space,
      record.key,
      record.version,
    );
    if (files?.some((file) => file.group !== "support")) return { href, files };
  }
  function sentQuestions(record: SpaceTask): SponsorQuestion[] {
    const sent = record.href
      ? memberEffects?.taskWork?.[record.href]?.questions
      : undefined;
    if (!sent?.length) return [];
    const requests = sessionRequestInventory(session)
      .map(({ request }) => request)
      .filter((request) => request.target.href === record.href);
    return sent.flatMap((question, index) => {
      if (question.by !== reader.name) return [];
      const id = sponsorQuestionId(record, index);
      const request = requests.find((item) => item.id === id);
      if (!request) return [];
      const outcome = savedSpaceRequest(session, request);
      const status = outcome
        ? `${outcome.verb}${outcome.actor ? " by " + outcome.actor : ""} · ${outcome.answer}`
        : "Waiting on " +
          spaceAssignment(session, request, reader.name).assigned;
      return [{ topic: question.topic, words: question.words, status }];
    });
  }
  const chapter = url.searchParams.get("at") ?? url.hash.slice(1);
  const addressedRequest = url.searchParams.get("request") ?? undefined;
  const outlineSpace = {
    id: space,
    href: slug
      ? routePath("space", { namespace: "rowanfield", space: slug })
      : routePath("namespace", { namespace: world.org.slug }),
  };
  const version = url.searchParams.get("v");
  const requestedVersion = version === null ? undefined : Number(version);
  const hasResultVersion =
    requestedVersion === undefined ||
    (Number.isInteger(requestedVersion) &&
      requestedVersion > 0 &&
      task &&
      (requestedVersion === task.task.version ||
        (space === "crew" &&
          task.task.key === "T-19" &&
          requestedVersion === 1) ||
        Object.values(resultCatalog?.versions ?? {}).some(
          ({ record, versions }) =>
            record.task === id &&
            !record.parent &&
            versions.some((copy) => copy.result === requestedVersion),
        ) ||
        Boolean(
          task.task.href &&
          memberEffects?.results[task.task.href]?.[requestedVersion],
        )));
  const { taskLive, taskQuestions, taskLiveState } = currentStoryTaskLive(
    session,
    outlineSpace,
    id,
    version,
    task?.task,
    reader,
    subview === "live",

    addressedRequest,
  );
  const anchor = url.hash.slice(1);
  const settledConfirmId = goal?.settledConfirmationId;
  const confirmationReceipt =
    settledConfirmId &&
    session.requestOutcome(
      storyRequestRecordKey(goal.spaceId, goal.id, settledConfirmId),
    );
  const acceptedGoal =
    goal &&
    confirmationReceipt &&
    (goal.finished === "Achieved" ||
      (!goal.request && Boolean(goal.deferredReason)))
      ? confirmationReceipt.confirmation?.goal
      : undefined;
  const liveGoal = acceptedGoal ?? goal;
  const goalLive =
    liveGoal && !version ? addressedGoalLive(liveGoal, anchor) : undefined;
  const at = url.searchParams.get("at");
  const chapterRef = at ?? anchor;
  const liveForAddress =
    anchor && goalLive
      ? goalLive.asks.reduce((scene, ask) => {
          const outcome = savedSpaceRequest(session, ask.request);
          return !outcome ||
            outcome.verb === "Withdrawn" ||
            ask.request.goalAction === "confirm"
            ? scene
            : settleGoalLive(scene, {
                ask: ask.id,
                verb: outcome.verb,
                answer: outcome.answer,
                picked: outcome.optionId !== undefined,
                actor: outcome.actor,
                actorId: outcome.actorId,
                reason: outcome.reason,
              });
        }, goalLive)
      : goalLive;
  const liveChapter = liveForAddress?.chapters.find(
    (item, index) =>
      item.id === chapterRef ||
      item.id === chapterRef.replace("chapter-", "ch") ||
      (at !== null && at === String(index + 1)),
  );
  const thing =
    anchor &&
    liveChapter?.things.find(
      (item) => item.id === anchor || item.aliases?.includes(anchor),
    );
  const validGoalLive =
    liveForAddress &&
    (!chapterRef || liveChapter) &&
    (!at || !anchor || thing || anchor === liveChapter?.id);
  function inboxCanDecide(request: Request) {
    if (!writable || inboxOutcomes[request.id] || heldPicks[request.id])
      return false;
    const current = currentRequest(session, request);
    return (
      !!current &&
      !savedSpaceRequest(session, current) &&
      spaceRequestAuthority(session, current, readerState, routedReader).canAct
    );
  }
  const lifecycleWritable =
    access.role === "Owner" &&
    canOpenSpace(space) &&
    !readOnly &&
    !namespaceHeld &&
    (signedIn?.access.availability ??
      (inheritedReader?.lifecycleWritable
        ? "ready"
        : inheritedReader?.access.availability) ??
      "ready") === "ready" &&
    (inheritedReader?.spaceId !== space ||
      (inheritedReader.lifecycleWritable ?? inheritedReader.writable));
  const routedReader = {
    viewer,
    access,
    writable,
    lifecycleWritable,
    namespaceHeld,
    spaceId: space,
    signedIn,
  };
  useLayoutEffect(() => {
    if (pinNamespace === world.org.slug && space === "crew") {
      session.pins.rememberSpaceSeed(
        "crew",
        () => {
          const catalog = taskCatalog(session, "crew");
          if (!catalog) return;
          return {
            pins: catalogPinSeed(catalog, "crew"),
            adopt: () => {
              session.setCatalog((current) => current ?? catalog);
            },
          };
        },
        true,
      );
    }
    return session.pins.useRouteAccess(
      (target, pinReader, record) => {
        if (pinReader.id !== access.id || pinReader.namespace !== pinNamespace)
          return { readable: false, writable: false, lead: false };
        const targetSpace = personalFrame.spaces.find(
          ({ id }) => id === target,
        );
        const authority = targetSpace && pinAuthority(target);
        if (!targetSpace || !authority)
          return { readable: false, writable: false, lead: false };
        return {
          readable: Boolean(
            storyFilePinReadable(session, pinReader.id, record) &&
            (record.kind !== "entry" ||
              currentStoryPinEntry(
                session,
                targetSpace,
                pinReader.id,
                authority,
                record.id,
              )) &&
            (record.kind !== "goal" ||
              currentStoryGoal(session, targetSpace, authority, record.id)) &&
            (record.kind !== "live-view" ||
              currentStoryOutlinePin(session, targetSpace, authority, record)),
          ),
          writable: authority.writable,
          lead: authority.role === "Owner" || authority.role === "Admin",
        };
      },
      { id: access.id, name: viewer.name, namespace: pinNamespace },
    );
  });
  const inboxRequest = url.searchParams.get("request") ?? undefined;
  const inboxSpace = url.searchParams.get("space");
  const requestAssignments =
    url.pathname === routePath("inbox") && !personal
      ? linkedRequestAssignments(
          session,
          inboxInventory,
          routedReader,
          inboxRequest,
          inboxSpace,
        )
      : undefined;
  const heldPicks = Object.fromEntries(
    inbox.flatMap((request) => {
      const held =
        writable &&
        !inboxOutcomes[request.id] &&
        heldSpaceRequest(session, request, access);
      return held ? [[request.id, held] as const] : [];
    }),
  );
  function updateRequest(
    request: Request,
    next?: Outcome,
    details?: SpaceAnswerDetails,
  ): SpaceAnswerResult {
    const current = currentRequest(session, request);
    if (!current || (next ? !inboxCanDecide(current) : !writable))
      return { kind: "refused" };
    return writeSpaceAnswer(
      session,
      current,
      readerState,
      routedReader,
      next,
      details,
    );
  }
  function decideRequest(
    request: Request,
    verb: string,
    answer: string,
    details?: SpaceAnswerDetails,
  ): SpaceAnswerResult {
    const refused = { kind: "refused" } as const;
    if (!inboxCanDecide(request)) return refused;
    if (request.target.section !== "tasks" || request.kind !== "Review")
      return updateRequest(request, { verb, answer }, details);
    const verdict =
      verb === "Accepted"
        ? "accepted"
        : verb === "Declined"
          ? "declined"
          : verb === "Changes requested"
            ? "changes"
            : undefined;
    const task = request.target.href
      ? spaceTaskAt(request.target.href, reader, catalog)?.task
      : undefined;
    const version = details?.version ?? request.submittedVersion;
    if (
      !task ||
      !verdict ||
      version === undefined ||
      (request.submittedVersion !== undefined &&
        request.submittedVersion !== version) ||
      !recordSpaceVerdict(
        session,
        task,
        reader,
        verdict,
        version,
        details?.reason,
        details,
      )
    )
      return refused;
    return {
      kind: "settled",
      outcome: {
        verb,
        answer: request.target.title,
        actor: reader.name,
        message: details?.reason,
      },
    };
  }
  let view: ReactNode;
  if (
    signedIn &&
    org === world.org.slug &&
    !organizationRole &&
    (leftStoryOrganization(session, signedIn) ||
      signedIn.fixtureSpace !== space)
  ) {
    view = undefined;
  } else if (settingsDestination) {
    function followSettings(target: string) {
      const next = packageRouteAddress(target, routeScope);
      if (!next || !isSampleDestination(next.id)) return false;
      navigate(next.href);
      return true;
    }
    view = (
      <RoutedSettingsStory.Provider
        value={{
          readerId: access.id,
          signedIn,
          session,
          frame: {
            ...personalFrame,
            ...(searchGroups && {
              onSearchSelect: ({ id }: { id: string }) => {
                followSettings(id);
              },
            }),
            personalLinks,
          },
          follow: followSettings,
        }}
      >
        {meIndex || profile ? (
          <Profile
            key={accountVisitKey}

            initial={meIndex ? "me-index" : "default"}
          />
        ) : notifications ? (
          <Notifications
            key={accountVisitKey}

            scenario="default"
          />
        ) : AccountSection ? (
          <AccountSection
            key={accountVisitKey}
            state={
              AccountSection === Security && url.hash === "#sessions"
                ? "sessions"
                : "default"
            }
          />
        ) : (
          <OrganizationMembers
            key={href}
            state="default"
            addressedUsername={orgMember}
            phone={phone}
          />
        )}
      </RoutedSettingsStory.Provider>
    );
  } else if (signIn) {
    view = <SettingsStoryDestination href={href} onBack={back} />;
  } else if (
    hasPersonalLanding &&
    session.personalNamespace.id === ownerNamespaceId
  ) {
    view = (
      <PersonalNamespace phone={phone} session={session} navigate={navigate} />
    );
  } else if (
    org === personalId &&
    slug &&
    slug !== "settings" &&
    session.personalNamespace.id === ownerNamespaceId
  ) {
    view = (
      <PersonalDestination
        href={href}
        phone={phone}
        session={session}
        canWrite={mayWrite}
        navigate={navigate}
        onBack={back}
      />
    );
  } else if (url.pathname === routePath("home") || url.pathname === "/") {
    const queue: LinkedHome["queue"] = {
      requests: namespaceScope ? [] : pending,
      pending: new Set(namespaceScope ? [] : pending.map(({ id }) => id)),
      receipts: Object.fromEntries(
        inbox.flatMap((request) => {
          const held = heldPicks[request.id];
          return held
            ? [
                [
                  request.id,
                  {
                    id: `${request.id}:${String(held.until)}`,
                    text: "Answered " + held.outcome.answer,
                    onUndo: ({ namespaceId }) => {
                      if (namespaceId !== sharedFrame.namespace.id)
                        return false;
                      return updateRequest(request).kind === "undone";
                    },
                  },
                ],
              ]
            : [];
        }),
      ),
      onAnswer: (request, answer, _hold, optionId, scope) => {
        if (scope.namespaceId !== sharedFrame.namespace.id) return false;
        const result = updateRequest(
          request,
          { verb: "Answered", answer },
          { pickedOptionId: optionId },
        );
        return result.kind === "held" || result.kind === "settled";
      },
      openReview: (request) => {
        if (!inboxCanDecide(request) || !request.target.href) return;
        if (request.kind === "Review" && request.target.section === "tasks") {
          if (request.submittedVersion === undefined) return;
          navigate(
            (request.target.href ?? request.target.spaceId) +
              "?view=review&v=" +
              String(request.submittedVersion),
          );
        } else {
          const target = requestHref(request);
          if (target) navigate(target);
        }
      },
    };
    const home = currentHomeRecords(
      session,
      reader,
      access.id,
      personalFrame,
      queue,
      pinNamespace,
      pinAuthority,
    );
    view = (
      <Home
        state={personal ? "personal-empty" : "default"}
        phone={phone}
        webBase={webBase}
        linked={{
          frame: {
            ...personalFrame,
            spaces: home.spaces,
            settingsNavigation: {
              sidebar: null,
              current: false,
              onOpenMe: () => {
                navigate(personalLinks.settings);
              },
            },
          },
          writable: writable,
          viewer: access.role === "Viewer",
          queue,
          changes: home.changes,
          widgets: home.widgets,
          layout: session.homeLayout,
          spaceWidgets:
            pinNamespace !== world.org.slug
              ? {}
              : spaceHomeWidgets(
                  session,
                  reader,
                  access.id,
                  navigate,
                  routePath("space", {
                    namespace: "rowanfield",
                    space: edited?.slug ?? "crew",
                  }),
                ),
          onLayoutChange: session.setHomeLayout,
          onNavigate: navigate,
        }}
      />
    );
  } else if (url.pathname === routePath("inbox"))
    view = (
      <Inbox
        key={href}
        state={changedReader ? "first-run" : "default"}

        phone={phone}
        linkedFrame={personalFrame}
        onRoutedNavigate={(target, returnToRequest) => {
          if (returnToRequest) {
            const source = new URL(href, location.origin);
            source.searchParams.set("request", returnToRequest);
            navigate(source.pathname + source.search + source.hash, true);
          }
          navigate(target);
        }}
        initialRequest={inboxRequest}
        linkedQueue={{
          requests: namespaceScope
            ? []
            : url.searchParams.has("space")
              ? inbox.filter(
                  ({ target }) =>
                    target.spaceId === url.searchParams.get("space"),
                )
              : inbox,
          outcomes: {
            ...inboxOutcomes,
            ...Object.fromEntries(
              Object.entries(heldPicks).map(([id, held]) => [id, held.outcome]),
            ),
          },
          heldPicks,
          addressedActivity: requestAssignments?.addressed,
          assignmentHistory: requestAssignments?.history ?? [],
          assignments: requestAssignments?.assignments ?? {},
          chatHint: (request) => {
            if (!inboxCanDecide(request)) return;
            const current = spaceAssignment(session, request, reader.name);
            return sampleRequestChatHint({
              request,
              recipientId: current.assignedId,
              readerId: (accessInSpace(request.target.spaceId) ?? access).id,
              askerId: request.askerId,
              connections: spaceRequestConnections(
                session,
                request.target.spaceId,
              ),
              authoringAgents: current.task?.agentId
                ? [current.task.agentId]
                : undefined,
            });
          },
          spaceId: inboxSpace ?? undefined,
          onTransfer: (subject, person, reason) => {
            if (
              subject.namespaceId === world.org.slug &&
              subject.targetId === subject.id &&
              inbox.some(
                ({ id, target }) =>
                  id === subject.id && target.spaceId === subject.spaceId,
              )
            )
              requestAssignments?.assign(subject.id, person, reason);
          },
          canDecide: (request) =>
            inbox.some(({ id }) => id === request.id) &&
            inboxCanDecide(request),
          onDecision: (subject, binding, answer, details) => {
            const request = inbox.find((item) => item.id === subject.id);
            const verb = request && decisionVerb(request, subject, binding);
            if (!request || !verb || !inboxCanDecide(request)) return;
            const result = decideRequest(
              request,
              verb,
              answer,
              request.goalAction === "confirm" &&
                request.submittedVersion !== undefined &&
                typeof binding.version === "number"
                ? { ...details, version: details?.version ?? binding.version }
                : details,
            );
            if (result.kind === "refused" || result.kind === "undone") return;
            return {
              outcome: result.outcome,
              held:
                result.kind === "held"
                  ? { until: result.until, pickedOptionId: result.optionId }
                  : undefined,
              undo:
                result.kind === "held"
                  ? decisionActions(request).undo
                  : undefined,
            };
          },
          onUndo: (subject, binding) => {
            const request = inbox.find((item) => item.id === subject.id);
            if (
              request &&
              subject.namespaceId === world.org.slug &&
              request.target.spaceId === subject.spaceId &&
              subject.id === subject.targetId &&
              binding.version === (request.submittedVersion ?? 1)
            )
              updateRequest(request);
          },
          singleKeyShortcuts: session.shortcuts,
          onSingleKeyShortcutsChange: session.setShortcuts,
        }}
      />
    );
  else if (url.pathname === routePath("feed"))
    view = (
      <Feed
        key="feed"
        phone={phone}

        state={namespaceScope ? "empty" : noticeState}
      />
    );
  else if (org === "agents") {
    const seed = rosterSample("default");
    const permitted = signedIn
      ? signedInAgentAccess(signedIn, personal)
      : () => true;
    const inventory = (session.agents ?? seed).filter(permitted);
    const agentId = slug || undefined;
    const panel = url.searchParams.get("view") === "agents";
    const agentWritable = writable && !namespaceHeld && !namespaceScope;
    function updateAgents(
      update: (
        records: readonly AgentStoryRecord[],
      ) => readonly AgentStoryRecord[],
    ) {
      if (!agentWritable) return;
      session.setAgents((current) => {
        const prior = current ?? seed;
        const next = new Map(
          update(prior.filter(permitted)).map((record) => [record.id, record]),
        );
        return prior.flatMap((record) => {
          if (!permitted(record)) return [record];
          const changed = next.get(record.id);
          return changed ? [changed] : [];
        });
      });
    }
    const records = inventory.map((record) =>
      projectAgentRequest(session, record, readerState, routedReader),
    );
    const accessible =
      !agentId || !signedIn || inventory.some(({ id }) => id === agentId);
    const showPanel = signedIn ? agentId || panel : space || panel;
    if (section || !accessible) view = undefined;
    else if (showPanel)
      view = (
        <Agent
          phone={phone}

          addressedAgent={slug || undefined}
          state={space ? "default" : "list"}
          linked={
            signedIn && {
              ids: new Set(inventory.map(({ id }) => id)),
              updateRecords: updateAgents,
              writable: agentWritable,
            }
          }
        />
      );
    else
      view = (
        <AgentRoster
          key={
            signedIn && agentId
              ? `${namespaceAccount.href}:${agentId}`
              : namespaceAccount.href
          }
          mode={
            namespaceScope || (changedReader && !frame.spaces.length)
              ? "empty-account"
              : signedIn && access.role === "Viewer"
                ? "viewer"
                : changedReader && records.length === 0
                  ? "no-agents"
                  : "default"
          }
          phone={phone}

          linked={{
            records: namespaceScope ? [] : records,
            ...(signedIn && {
              addressedAgent: agentId,
              writable: agentWritable,
              updateRecords: updateAgents,
            }),
            onNavigate: navigate,
            onOpenAgent: (id) => {
              navigate(routePath("agent", { name: id }) + url.search);
            },
          }}
        />
      );
  } else if (org === world.org.slug) {
    if (tail.length && !worldFile && section !== "knowledge") view = undefined;
    else if ((space === "spaces" || !space) && !section)
      view = (
        <Directory
          key="directory"
          state="default"

          phone={phone}
          access={access}
          memberSession={session.members}
          routedPopulation={Object.fromEntries(
            [
              ...world.spaces,
              ...(session.partnerMembers.state ? [partnerSpace] : []),
            ].map(({ id }) => {
              const open =
                id !== "research" &&
                (id !== "crew" ||
                  (session.settings?.visibility ?? "Open") === "Open");
              if (
                signedIn
                  ? !canOpenSpace(id) && !open && organizationRole !== "Admin"
                  : !mayReadSpace(session, id, access.id)
              )
                return [id, null];
              const rows = (
                membersOf(session, id).state?.rows ??
                rosterFixtures("default", id)
              ).filter((row) => !row.left);
              return [
                id,
                {
                  people: rows.length,
                  agents:
                    id === "crew"
                      ? activeCrewAgents(session).length
                      : rows.reduce(
                          (count, row) => count + row.agents.length,
                          0,
                        ),
                  faces: rows.map((row) => row.name),
                },
              ];
            }),
          )}
          routedSpace={edited}
          onRoutedNavigate={navigate}
          onRoutedJoin={
            signedIn && organizationRole ? joinRoutedSpace : undefined
          }
        />
      );
    else if (
      (!knownSpace && space !== spaceContext?.slug) ||
      spaceContext?.deleted ||
      !canOpenSpace(space)
    )
      view = undefined;
    else if (worldFile && routeSpace) {
      const taskKey = /^files\/(T-\d+)$/u.exec(worldFile.directory)?.[1];
      const taskHref = taskKey && `${routeSpace.href}/tasks/${taskKey}`;
      const taskRecord =
        taskKey &&
        spaceTaskAt(
          routePath("task", {
            namespace: world.org.slug,
            space: space,
            key: taskKey,
          }),
          reader,
          catalog,
          roomTasks,
        )?.task;
      const fileHref =
        routeSpace.href +
        sampleFileAddress(worldFile).slice(
          routePath("space", { namespace: world.org.slug, space: space })
            .length,
        );
      const file = addressedSampleFile(
        worldFile,

        fileHref,
        taskRecord && taskKey && taskHref
          ? {
              key: taskKey,
              title: taskRecord.title,
              href: taskHref,
              sponsor: taskRecord.sponsor,
            }
          : undefined,
      );
      const owner = worldFile.directory.replace(/\/files$/u, "");
      const [, goalKey, checkKey] =
        /^goals\/(G-\d+)\/checks\/(C-\d+)$/u.exec(owner) ?? [];
      const returnTo =
        goalKey && checkKey
          ? routePath("goal", {
              namespace: world.org.slug,
              space,
              key: goalKey,
            })
          : taskHref || `${routeSpace.href}/${owner}`;
      const recordHref = fileHref + url.search;
      view = (
        <File
          key={`${access.id}:${recordHref}`}
          state="default"
          phone={phone}

          recordHref={recordHref}
          records={[file]}
          fileSession={addressedFiles}
          goalSession={scopeMembers.findings}
          memberSession={scopeMembers}
          context={{
            authority: reader,
            readOnly: !writable && access.role !== "Viewer",
            entryAttachment: section === "knowledge",
            knowledgeAttachmentHref:
              section === "knowledge"
                ? sampleFileAddress(worldFile)
                : undefined,
            onRetry: () => {},
          }}
          origin={{
            label: checkKey
              ? "Back to check"
              : taskKey
                ? "Back to task"
                : "Back to entry",
            onBack: () => {
              navigate(returnTo);
            },
          }}
          routed={{ space: routeSpace, access, tasks: roomTasks, navigate }}
        />
      );
    } else if (registeredAttachment?.attached && routeSpace) {
      const recordHref = registeredAttachment.href + url.search;
      view = currentStoryKnowledgeFile(
        session,
        space,
        access.id,
        registeredAttachment.href,
      ) ? (
        <FileDetail
          key={`${access.id}:${recordHref}`}
          state={noticeState}
          phone={phone}

          recordHref={recordHref}
          records={[registeredAttachment]}
          attachmentFile={addressedFiles.attachments[registeredAttachment.href]}
          fileSession={addressedFiles}
          goalSession={scopeMembers.findings}
          memberSession={scopeMembers}
          origin={
            searchVisit ? undefined : { label: "Back to previous page", onBack }
          }
          context={{
            authority: reader,
            entryAttachment: true,
            knowledgeAttachmentHref: registeredAttachment.href,
            readOnly: !writable && access.role !== "Viewer",
            onRetry: () => undefined,
          }}
          routed={{ space: routeSpace, access, tasks: roomTasks, navigate }}
        />
      ) : undefined;
    } else if (space !== "crew" && section === "files" && !id && routeSpace) {
      const taskKey = url.searchParams.get("task") ?? undefined;
      const task = taskKey
        ? roomTasks.find(({ key }) => key === taskKey)
        : undefined;
      const files = storySpaceFiles(session, routeSpace, access.id, taskKey);
      view = (
        <SampleAppFrame
          {...baseFrame}
          {...personalFrame}
          area="spaces"
          spaceId={space}
          section="files"
          breadcrumb={{
            ancestors: [{ label: routeSpace.name, href: routeSpace.href }],
            current: "Files",
          }}
          onNavigate={navigate}
          onSignOut={() => {
            navigate(routePath("sign_in"));
          }}
          singleKeyShortcuts={session.shortcuts}
          onSingleKeyShortcutsChange={session.setShortcuts}
          scrollPhoneWorkspace
        >
          <PageHeader
            title="Files"
            description={task?.title ?? taskKey ?? routeSpace.name}
          />
          {taskKey && (
            <p>
              {files.length} {files.length === 1 ? "file" : "files"}
            </p>
          )}
          <SampleFileRows
            records={files}
            onOpen={({ href }) => {
              navigate(href);
            }}
          />
        </SampleAppFrame>
      );
    } else if (section === "goals" && subview === "history" && goal)
      view = (
        <History
          key={href}
          phone={phone}

          state={
            space === "research" && id === "G-3" ? "finished" : readerState
          }
          addressedGoal={goal}
          addressedChapter={url.hash.slice(1)}
        />
      );
    else if (
      section === "goals" &&
      subview === "live" &&
      goalLive &&
      validGoalLive
    )
      view = (
        <GoalLive
          key={href}
          state="default"
          addressedScene={goalLive}
          addressedChapter={liveChapter?.id}
          addressedRecord={thing ? thing.id : undefined}
          addressedRequest={
            goalLive.asks.find(({ request }) => request.id === addressedRequest)
              ?.id
          }
          readOnly={!writable}
          linked={{
            reader: viewer.name,
            readerId: access.id,
            pursuingAgentId: goal?.agent?.id,
            connectionsFor: (request) =>
              inboxCanDecide(request)
                ? spaceRequestConnections(session, request.target.spaceId)
                : [],
            role:
              access.role === "Viewer"
                ? "viewer"
                : goal?.ownerId === access.id
                  ? "owner"
                  : "member",
            canDecide: (request) => inboxCanDecide(request),
            recipientFor: (request) => {
              const { assigned, assignedId } = spaceAssignment(
                session,
                request,
                viewer.name,
              );
              return assignedId
                ? { name: assigned, id: assignedId }
                : undefined;
            },
            read: (request) => {
              const outcome = savedSpaceRequest(session, request);
              if (!outcome) return heldSpaceRequest(session, request, access);
              return { outcome };
            },
            decide: (request, decision) => {
              if (decision) {
                decideRequest(request, decision.verb, decision.answer, {
                  ...decision.details,
                  reason: decision.reason,
                  pickedOptionId:
                    decision.optionId ?? decision.details?.pickedOptionId,
                  passes: decision.passes,
                });
              } else updateRequest(request);
            },
            navigate,
          }}
          phone={phone}
        />
      );
    else if (section === "goals" && goal && !subview) {
      view = (
        <GoalTermsOwner.Provider
          value={linked.owner(
            goal,
            reader.name,
            writable,
            (recipient) => {
              offerGoalOwnership(scopeMembers, access, goal, recipient);
            },
            (before, after) => {
              recordGoalMembershipEffects(
                scopeMembers,
                access,
                before,
                after,
                roomTasks,
              );
            },
            goalOwnershipCandidates(scopeMembers, access),
            access.id,
          )}
        >
          <Goal
            key={href}
            state="active"
            record={goal}
            recordAccess={access}
            ownership={goalOwnershipOffer(scopeMembers, access, goal)}
            phone={phone}

            recordFrame={frame}
            recordViewer={viewer}
            paymentHistory={
              space === "crew" && goal.key === "G-1"
                ? memberEffects?.crewRequests.payment
                : undefined
            }
            paymentTransfer={
              space === "crew" && goal.key === "G-1"
                ? memberEffects?.crewRequests.transfers["R-33"]
                : undefined
            }
            onPaymentRecorded={(verb, reason) => {
              if (
                writable &&
                space === "crew" &&
                goal.request?.id === "R-33" &&
                goal.request.mayDecide
              )
                recordCrewPayment(scopeMembers, access, verb, reason);
            }}
            onExit={searchVisit ? undefined : onBack}
            onCheckRecorded={(check) => {
              if (writable) linked.save(goal, check, access.id);
            }}
            onRecordLink={(next) => {
              navigate(next);
              return true;
            }}
          />
        </GoalTermsOwner.Provider>
      );
    } else if (!id && section === "goals")
      view = (
        <Goals
          key={href}
          phone={phone}

          state="default"
          nearestDeadline={url.searchParams.get("sort") === "deadline"}
          spaceFixture={
            frame.spaces.find(({ id: key }) => key === space) ??
            sharedFrame.spaces.find(({ id: key }) => key === space)
          }
          shell={{
            counts: frame.counts,
            viewer,
            spaces: frame.spaces,
            access,
            memberSession: scopeMembers,
            tasks: roomTasks,
          }}
          onExit={onBack}
        />
      );
    else if (space === "crew" && section === "files") {
      const attached = session.fileSession.records[canonicalPath];
      const match = matchRoute(canonicalPath);
      const addressedPath =
        match?.id === "file" ? match.params.path : undefined;
      const catalogue = session.catalog
        ? Object.values(session.catalog.versions).map(({ record }) => record)
        : fileRecords;
      const isCatalogueFile =
        attached &&
        addressedPath &&
        catalogue.some(
          ({ filename, task }) => fileHref(filename, task) === canonicalPath,
        );
      const fileSelection = {
        library: url.searchParams.get("view") === "all" ? "page" : undefined,
        task: url.searchParams.get("task") ?? undefined,
        query: url.searchParams.get("q") ?? undefined,
      };
      const registeredLink = addressedPath
        ? session.fileSession.links[
            storyLinkHref(
              routePath("space", { namespace: "rowanfield", space: "crew" }),
              addressedPath,
            )
          ]
        : undefined;
      view =
        registeredLink || (attached && !isCatalogueFile) ? (
          <FileDetail
            key={href}
            state={noticeState}
            recordHref={registeredLink ? undefined : canonicalAddress}
            records={attached ? [attached] : undefined}
            recordLink={registeredLink}
            linkId={addressedPath}
            fileSession={session.fileSession}
            memberSession={scopeMembers}
            phone={phone}
            origin={
              searchVisit
                ? undefined
                : { label: "Back to previous page", onBack }
            }
            context={{
              authority: reader,
              entryAttachment: attached?.attached,
              readOnly: !writable,
              onRetry: () => undefined,
            }}
          />
        ) : (
          <Files
            key={href}
            phone={phone}
            recordAddress={
              addressedPath
                ? { href: canonicalAddress, onBack: back }
                : undefined
            }
            selection={fileSelection}
            state={noticeState}
            spaceContext={spaceContext}
          />
        );
    } else if (
      section === "tasks" &&
      subview === "live" &&
      taskLive &&
      (!chapter || taskLive.chapters.some(({ id }) => id === chapter))
    )
      view = (
        <TaskLive
          key={href}
          state={taskLiveState ?? "working"}
          scene={taskLive}
          linkedAnswers={{
            records: taskQuestions?.records ?? {},
            onPick: (subject, text, optionId) => {
              const request = inboxInventory.find(
                ({ request }) =>
                  subject.requestRecordId &&
                  request.recordId === subject.requestRecordId &&
                  request.target.objectId === subject.recordId &&
                  request.target.spaceId === subject.spaceId &&
                  isTaskOutlineRequest(request, space, taskLive.key),
              )?.request;
              if (request)
                updateRequest(
                  request,
                  text === undefined
                    ? undefined
                    : { verb: "Answered", answer: text },
                  { pickedOptionId: optionId },
                );
            },
          }}
          recordFrame={frame}
          onLinkedVerdict={(version, outcome, reason) =>
            !!task &&
            recordSpaceVerdict(
              session,
              taskAfterMemberChange(task.task, memberEffects),
              reader,
              outcome === "returned" ? "changes" : outcome,
              version,
              reason,
            )
          }
          onLinkedNavigate={navigate}
          onLinkedBack={onBack}
          phone={phone}

          addressedChapter={chapter || undefined}
          addressedRequest={taskQuestions?.selected}
          readOnly={!writable}
        />
      );
    else if (section === "tasks" && task && !subview && hasResultVersion) {
      const taskAddress = task.task.href ?? url.pathname;
      const record = projectSpaceTask(
        session,
        task.task,
        reader,
        memberEffects,
      );
      const permissions = reviewPermissions(record, reader);
      const caseFiles = taskResultFiles(
        resultCatalog,
        spaceContext?.slug ?? space,
        record.key,
        requestedVersion ?? record.version,
      );
      view = (
        <Task
          key={href}
          state={fixtureState(record)}
          phone={phone}

          task={record}
          selectedVersion={requestedVersion}
          reader={reader.name}
          resultVersions={memberResults?.[taskAddress]}
          fileRecords={
            space === "crew" ? session.fileSession.records : undefined
          }
          sentQuestions={sentQuestions(record)}
          workSession={scopeMembers}
          workAccess={access}
          taskFiles={caseFiles}
          readerFrame={{
            ...frame,
            viewer,
            ...(searchGroups && { searchGroups }),
          }}
          onTestedChange={(version, tested) => {
            if (!writable || version !== record.version) return;
            scopeMembers.update((previous) => {
              const state =
                previous ?? initialMemberState("default", access, space);
              return {
                ...state,
                results: withTaskResult(state.results, taskAddress, version, {
                  tested,
                }),
              };
            });
          }}
          space={task.space}
          canAct={writable}
          canReview={permissions.mayReview}
          answer={taskAnswerControls(
            scopeMembers,
            task.task,
            record,
            access,
            url.searchParams.get("request"),
          )}
          canAccept={permissions.mayAccept}
          fullPage
          requestedReview={url.searchParams.get("request") ?? undefined}
          reviewOpen={
            url.searchParams.get("view") === "review" ||
            url.searchParams.has("request")
          }
          navigate={navigate}
          onClose={back}
          onVerdict={(verb, version, reason, details) => {
            return recordSpaceVerdict(
              session,
              taskAfterMemberChange(task.task, memberEffects),
              reader,
              verb,
              version,
              reason,
              details,
            );
          }}
        />
      );
    } else if (section === "tasks" && !id) {
      const mode = url.searchParams.get("view");
      const goalKey = url.searchParams.get("goal");
      const mapGoal =
        mode === "map" && hasGoalMapSample(space, goalKey) ? goalKey : null;
      const historyEntry = storyHistory();
      const previous =
        !searchVisit && historyEntry?.sampleDestination === href
          ? historyEntry.previousDestination
          : undefined;
      const from = previous
        ? packageRouteAddress(previous, routeScope)?.id
        : undefined;
      const fromFile =
        from === "file" || from === "files" || from === "goal_check_file";
      view = (
        <Tasks
          key={href}
          state={
            mapGoal === "G-1"
              ? "map"
              : mapGoal === "G-301"
                ? "map-none"
                : mode === "board"
                  ? "board-default"
                  : "default"
          }
          addressedSpace={space}
          evidenceFor={evidenceFor}
          onOpenEvidence={(to, tasks) => {
            openTaskFrom(to, { tasks });
          }}
          restoredAddress={
            origin && "tasks" in origin ? origin.tasks : undefined
          }
          roomTasks={roomTasks}
          sentQuestions={sentQuestions}
          routedFiles={space === "crew" ? session.fileSession : undefined}
          phone={phone}

          access={access}
          memberSession={scopeMembers}
          onBack={fromFile ? back : undefined}
        />
      );
    } else if (!id && (section === "activity" || section === "feed"))
      view = (
        <Feed
          key={space}
          activity
          phone={phone}

          addressedSpace={space}
          state={noticeState}
        />
      );
    else if (knowledgeRoot && routeSpace) {
      const location = spaceKnowledgeLocation(
        knowledgeRoot,
        id === undefined
          ? []
          : [id, ...(subview === undefined ? [] : [subview, ...tail])],
        space === "crew" && subview === undefined
          ? id === "crew-limits"
            ? "crew-plan-limits"
            : id
          : undefined,
      );
      const entry = location?.entryId;
      const library = {
        root: knowledgeRoot,
        space: routeSpace,
        location,
        onChange: (root: Folder) => {
          session.setKnowledge((prior) => ({ ...prior, [knowledgeKey]: root }));
        },
      };
      view = !location ? undefined : entry ? (
        <KnowledgeEntry
          key={`${knowledgeKey}:${href}`}
          state={id === "crew-limits" ? "contents" : "default"}
          entryId={entry}

          phone={phone}
          linkedLibrary={library}
          routedFiles={addressedFiles}
          handoff={{
            access: {
              ...access,
              availability: writable ? access.availability : "read-only",
            },
            session: scopeMembers,
            frame,
            onBack,
          }}
        />
      ) : (
        <Knowledge
          key={`${knowledgeKey}:${href}`}
          state={
            access.role === "Viewer"
              ? "viewer"
              : !writable
                ? "readonly"
                : access.role === "Contributor"
                  ? "contributor"
                  : "default"
          }

          phone={phone}
          linkedLibrary={library}
        />
      );
    } else if (section === "members" && !id)
      view = (
        <Members
          key={space}
          state="default"

          phone={phone}
          access={access}
          spaceId={space}
          onOpenTask={(to, members) => {
            openTaskFrom(to, { members });
          }}
          restoredAddress={
            origin && "members" in origin ? origin.members : undefined
          }
          spaceName={partner ? partnerSpace.name : undefined}
          roomTasks={roomTasks}
          connectedAgentIds={
            space === "crew"
              ? activeCrewAgents(session).map(({ id }) => id)
              : undefined
          }
          session={scopeMembers}
          onReturn={onBack}
        />
      );
    else if (
      space === "crew" &&
      section === "settings" &&
      !id &&
      (access.role === "Owner" || access.role === "Admin")
    )
      view = <Settings phone={phone} state={noticeState} />;
    else if (
      (space === "crew" ||
        partner ||
        worldOverview ||
        space === spaceContext?.slug) &&
      !id &&
      (!section || section === "overview")
    )
      view = (
        <Overview
          key={space}

          phone={phone}
          state={
            partner ||
            (space === "crew" && session.populationScene === "worst-case")
              ? (session.populationScene ?? noticeState)
              : noticeState
          }
          spaceContext={spaceContext}
          linkedSession={session}
        />
      );
  }
  function retainRecord(
    target: string,
    frame?: DestinationFrame,
    origin?: DestinationOrigin,
  ) {
    const selected =
      origin?.signedIn ??
      suppliedReader ??
      sampleReader(
        frame?.viewer ?? viewer,
        origin?.access ?? access,
        frame?.spaceId ?? routedReader.spaceId,
      );
    const activeScope = intersectSampleRouteScope(routeScope, frame);
    const route = admittedSampleDestination(target, activeScope);
    const frameNamespace =
      frame &&
      (
        packageRouteAddress(frame.namespace.href, {}) ??
        sampleRouteAddress(webBase, frame.namespace.href, {})
      )?.params.namespace;
    if (!route) return;
    retain(
      inDestinationNamespace(route.href, frameNamespace ?? namespaceScope),
      {
        ...activeScope,
        phone: origin?.phone ?? phone,
        reader: selected && {
          viewer: selected.viewer,
          access: selected.access,
          authMethod: selected.authMethod,
          personal: selected.personal,
          fixture: selected.fixture,
          fixtureSpace: selected.fixtureSpace,
        },
      },
    );
  }

  return (
    <SampleRouteScope.Provider value={routeScope}>
      <RoutedReader.Provider value={routedReader}>
        <RoutedFrame.Provider value={personalFrame}>
          <StoryAppearanceOwner.Provider value={ownsAppearance}>
            <RetainSampleRecord.Provider value={retainRecord}>
              <SampleRoute.Provider value={navigate}>
                <SpaceStoryLinks navigate={navigate}>
                  <SignedInFrameScope.Provider
                    value={signedIn ? personalFrame : undefined}
                  >
                    <Suspense fallback={<AddressStateView state="loading" />}>
                      <SettingsAddressVisit.Provider value={searchVisit}>
                        {(searchVisit ||
                          (view && !settingsDestination && !signIn)) && (
                          <div className={css.previewBack}>
                            <Button
                              variant="ghost"
                              size="page-action"
                              leadingIcon={ArrowLeft}
                              onClick={back}
                            >
                              Back to previous page
                            </Button>
                          </div>
                        )}
                        {view ||
                          (signedIn ? (
                            <SampleAppFrame
                              {...baseFrame}
                              {...personalFrame}
                              area={
                                phone && !frame.spaces.length
                                  ? "settings"
                                  : "spaces"
                              }
                              spaceId={undefined}
                              section={undefined}
                              breadcrumb={undefined}
                              hideDesktopHeader

                              scrollPhoneWorkspace
                              searchGroups={personalFrame.searchGroups}
                              onSearchSelect={({ id }) => {
                                navigate(id);
                              }}
                              singleKeyShortcuts={session.shortcuts}
                              onSingleKeyShortcutsChange={session.setShortcuts}
                              onNavigate={navigate}
                              onSignOut={() => {
                                navigate(routePath("sign_in"));
                              }}
                            >
                              <AddressStateView
                                state="no-access"
                                phone={phone}
                                backLabel="Go to the Inbox"
                                onBack={() => {
                                  navigate(routePath("inbox"));
                                }}
                              />
                            </SampleAppFrame>
                          ) : (
                            <main>
                              <AddressStateView
                                state="unknown"
                                phone={phone}
                                backLabel="Back to previous page"
                                onBack={back}
                              />
                            </main>
                          ))}
                      </SettingsAddressVisit.Provider>
                    </Suspense>
                  </SignedInFrameScope.Provider>
                </SpaceStoryLinks>
              </SampleRoute.Provider>
            </RetainSampleRecord.Provider>
          </StoryAppearanceOwner.Provider>
        </RoutedFrame.Provider>
      </RoutedReader.Provider>
    </SampleRouteScope.Provider>
  );
}
