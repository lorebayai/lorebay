import { useTranslations } from "#translator";
import { formats } from "@lorebay/ui/format";
import { retryAgentPrompt } from "./agent-status";
import { AppFrame, FrameWebBase } from "../shell/app-frame";
import { sampleNavigation } from "./frame";
import { sampleCounts } from "./frame";
import { matchRoute, routePath } from "../routes";
import { useSampleMe } from "./me-navigation";
import { world } from "@lorebay/ui/story-data";
import {
  useContext,
  useEffect,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import {
  MyAgentsView,
  type MyAgentsViewProps,
} from "../views/agents/my-agents/my-agents-view";
import {
  agentToolFilterValue,
  groupFor,
  groups,
  matchingAgents,
  sortAgents,
  type AgentActions,
  type AgentDecision,
  type AgentOrder,
  type AgentRecord,
} from "../views/agents/my-agents/model";
import type { DisconnectSubject } from "../views/agents/disconnect/disconnect-dialog";
import type { ToolConnection } from "../views/agents/join-prompt/join-view";
import { sharedFrame } from "./frame";
import {
  agentAnswerKey,
  useStandaloneAgentAnswers,
  type AgentAnswerSubject,
} from "./story-session";
import { decisionActions } from "./inbox";
import { mountedStoryFrame, withStorySearch } from "./frame-search";
import {
  personalAgentRoster,
  storyNamespaceCounts,
} from "./my-agents-namespaces";
import {
  personalSpaceJoinPrompt,
  personalSpaceNamespace,
} from "./personal-space";
import {
  currentPersonalSpace,
  inDefaultOrganization,
  PersonalSpaceDestination,
} from "./personal-space-route";
import { personalSettingsLinks } from "./settings";
import {
  heldSpaceRequest,
  savedSpaceRequest,
  SpaceStoryDestination,
  SpaceStoryLinks,
  spaceRequestAuthority,
  useRoutedSpaceFrame,
  useProvidedStorySession,
  useSpaceStoryNavigation,
  useSpaceStoryReader,
  useSpaceStorySession,
  writeSpaceAnswer,
} from "./space-story-route";
import {
  activeWork,
  agentServer,
  agentSpaces,
  briar,
  cedar,
  createSpaceHref,
  followUpPrompt,
  joinTargets,
  joinTools,
  larkRecord,
  moss,
  newGoalHref,
  renamePrompt,
  rosterSample,
  stopPrompt,
  namespaceTarget,
  pluginRequest,
  codexPluginRequest,
  tern,
} from "./people";

type DisconnectPick = {
  kind: "all" | "agent" | "space" | "sign-in" | "shared";
  recordId?: string;
  itemId?: string;
};

type StoryProps = {
  mode: string;
  /** The card a person without a connected tool sees. */
  connect?: ReactNode;
  /** The org a person in no space has a space to join in. */
  openSpaces?: string;
  phone?: boolean;
  linked?: {
    records: readonly AgentRecord[];
    addressedAgent?: string;
    writable?: boolean;
    updateRecords?: (
      update: (records: readonly AgentRecord[]) => readonly AgentRecord[],
    ) => void;
    onNavigate: (href: string) => void;
    onOpenAgent: (id: string) => void;
  };
  refusals?: Readonly<Record<string, string>>;
  myAgentsBand?: ReactNode;
  myAgentsSetupLine?: ReactNode;
  setupCardLine?: ReactNode;
  agentRefusalEnd?: Readonly<Record<string, ReactNode>>;
  widgets?: Pick<
    MyAgentsViewProps,
    "agentSpend" | "connectedTools" | "returnedAndFailed"
  >;
  /** Serves the roster in pages: the rows loaded so far, and what comes next. */
  paged?: {
    loaded: number;
    next: "more" | "failed" | "end";
    filters?: MyAgentsViewProps["filters"];
  };
};
type Selection = MyAgentsViewProps["selection"];
type History = NonNullable<MyAgentsViewProps["history"]>[number];
type FilterSelections = MyAgentsViewProps["filters"];

const namespace = world.org.name;
const emptyPersonalHref = routePath("namespace", {
  namespace: world.me.personal,
});
const launchRequestId = larkRecord.request.id;
const historyItem = (record: AgentRecord): History => ({
  ...record,
  historyLine: "by you · Nov\u00a025",
});

/** States that are another state with the plugin suggested on it. */
const pluginStates: Readonly<Record<string, string>> = {
  "plugin-join": "join-prompt",
  "plugin-connected": "connected",
  "plugin-codex-join": "join-prompt",
  "plugin-row": "list",
};

function startingSelection(
  mode: string,

  phone: boolean,
): Selection {
  if (
    mode === "viewer-detail" ||
    mode === "details" ||
    mode === "details-served"
  )
    return { kind: "agent", id: moss.id };
  if (mode === "details-one-signin")
    return { kind: "agent", id: larkRecord.id };
  if (mode === "reconnect") return { kind: "agent", id: tern.id };
  if (mode === "waiting-on-another" && phone)
    return { kind: "agent", id: cedar.id };
  if (
    [
      "join-prompt",
      "connect-tool",
      "pick-tool",
      "connect-waiting",
      "connected",
      "connect-expired",
      "admin-waiting",
      "join-prompt-ready",
      "connect-codex",
      "connect-codex-waiting",
      "connect-antigravity",
      "connect-antigravity-waiting",
      "antigravity-message-shown",
      "connect-cursor",
      "connect-claude",
      "message-shown",
    ].includes(mode)
  )
    return { kind: "join" };
  if (
    [
      "default",
      "waiting",
      "own-page",
      "approval-no-task",
      "answer-held",
    ].includes(mode)
  )
    return { kind: "request", id: launchRequestId };
  return null;
}

function startingDisconnect(mode: string): DisconnectPick | undefined {
  switch (mode) {
    case "disconnect-one":
    case "disconnect-private-goal":
      return { kind: "agent", recordId: moss.id };
    case "disconnect-space":
      return { kind: "space", recordId: moss.id, itemId: agentSpaces[0].id };
    case "disconnect-sign-in":
      return { kind: "sign-in", recordId: moss.id, itemId: "claude-old" };
    case "disconnect-shared":
      return { kind: "shared", recordId: moss.id, itemId: "claude-current" };
    case "disconnect-all":
      return { kind: "all" };
    default:
      return;
  }
}

function startingConnection(mode: string): ToolConnection {
  if (mode === "join-prompt") return "linked";
  if (mode === "connected") return "connected";
  if (mode === "message-shown" || mode === "antigravity-message-shown")
    return "shown";
  if (
    mode === "connect-waiting" ||
    mode === "connect-codex-waiting" ||
    mode === "connect-antigravity-waiting"
  )
    return "waiting";
  if (mode === "connect-expired") return "expired";
  if (mode === "admin-waiting") return "admin";
  return "ready";
}

function removeAgentSpace(item: AgentRecord, spaceId: string): AgentRecord {
  if (!item.spaces.some(({ id }) => id === spaceId)) return item;
  const spaces = item.spaces.filter(({ id }) => id !== spaceId);
  const task = item.task?.spaceId === spaceId ? undefined : item.task;
  const request =
    item.request?.target.spaceId === spaceId ? undefined : item.request;
  const changed = task !== item.task || request !== item.request;
  if (!changed && spaces.length) return { ...item, spaces };
  return {
    ...item,
    spaces,
    task,
    request,
    status: request ? "Waiting on you" : task ? "Working" : "Idle",
    statusLabel: undefined,
    line:
      request?.question ??
      task?.title ??
      (spaces.length ? "Idle" : "No space yet"),
  };
}

function disconnectSubject(
  pick: DisconnectPick,
  records: readonly AgentRecord[],
  namespaceId: string,
  sponsorId: string,
  privateGoalOnly = false,
): DisconnectSubject | undefined {
  if (pick.kind === "all")
    return {
      kind: "all",
      namespaceId,
      sponsorId,
      namespace,
      showRelayedLink: true,
      count: records.length,
      work: activeWork(records),
      stopPrompt: stopPrompt(),
    };
  const record = records.find(({ id }) => id === pick.recordId);
  if (!record) return;
  if (pick.kind === "shared" || pick.kind === "sign-in") {
    const tool = record.signsIn.find(({ id }) => id === pick.itemId);
    if (!tool) return;
    const involved =
      pick.kind === "shared"
        ? records.filter((item) =>
            item.signsIn.some(({ id }) => id === tool.id),
          )
        : [record];
    return {
      kind: pick.kind,
      namespaceId,
      signInId: tool.id,
      namespace,
      showRelayedLink: true,
      relayedAgentId:
        pick.kind === "sign-in" && involved.length === 1
          ? involved[0]?.id
          : undefined,
      tool: tool.tool,
      agents: involved.map(({ id, name, signsIn }) => ({
        id,
        name,
        keepsWorking: signsIn.some((item) => item.id !== tool.id),
      })),
    };
  }
  if (pick.kind === "space") {
    const space = record.spaces.find(({ id }) => id === pick.itemId);
    if (!space) return;
    return {
      kind: "space",
      agentId: record.id,
      spaceId: space.id,
      namespaceId,
      namespace,
      name: record.name,
      space: space.name,
      showRelayedLink: true,
      relayedAgentId: record.id,
      stopPrompt:
        record.task?.spaceId === space.id ? stopPrompt(record) : undefined,
      work: activeWork([record], space.id),
      remaining: ["Other spaces and sign-ins stay connected."],
    };
  }
  return {
    kind: "agent",
    agentId: record.id,
    namespaceId,
    namespace,
    name: record.name,
    showRelayedLink: true,
    relayedAgentId: record.id,
    stopPrompt: stopPrompt(record),
    work: privateGoalOnly ? { goals: [], goalsCount: 1 } : activeWork([record]),
    remaining: record.signsIn.flatMap(
      (item) =>
        item.sharedWith?.map((name) => `${name} keeps its shared sign-in.`) ??
        [],
    ),
  };
}

function tally(values: readonly string[], value: string) {
  return values.filter((item) => item === value).length;
}

/** Counts only status and tool, as the server does. */
function pagedFilters(
  records: readonly AgentRecord[],
): NonNullable<MyAgentsViewProps["page"]>["filters"] {
  const statuses = records.map(({ status }) => groupFor(status)?.key ?? "");
  const tools = records.map(agentToolFilterValue);
  return [
    {
      id: "status",
      label: "Status",
      options: groups.map(({ key }) => ({
        value: key,
        label: key,
        count: tally(statuses, key),
      })),
    },
    {
      id: "space",
      label: "Space",
      options: [
        ...agentSpaces.map(({ id, name }) => ({ value: id, label: name })),
        ...(records.some(({ spaces }) => !spaces.length)
          ? [{ value: "unassigned", label: "No space yet" }]
          : []),
      ],
    },
    {
      id: "tool",
      label: "Tool",
      options: [
        ...new Map(
          records.map((record) => [
            agentToolFilterValue(record),
            record.vendor,
          ]),
        ),
      ].map(([value, label]) => ({ value, label, count: tally(tools, value) })),
    },
    {
      id: "connection",
      label: "Connection",
      options: [
        { value: "live", label: "Connected" },
        { value: "expired", label: "Needs sign-in" },
      ],
    },
  ];
}

const phoneLayout = "(width <= 640px)";

function subscribePhone(onChange: () => void) {
  const media = window.matchMedia(phoneLayout);
  media.addEventListener("change", onChange);
  return () => {
    media.removeEventListener("change", onChange);
  };
}

function useStoryPhone(forced: boolean) {
  return useSyncExternalStore(
    subscribePhone,
    () => forced || window.matchMedia(phoneLayout).matches,
    () => forced,
  );
}

function acceptedAgentSubject(
  record: AgentRecord,
  actorId: string,
  verb = "Answered",
): AgentAnswerSubject | undefined {
  const request = record.request;
  if (!request) return;
  const action = decisionActions(request).inline[verb];
  if (!action || action.targetId !== request.id) return;
  if (request.target.href) {
    const target = matchRoute(request.target.href)?.params;
    if (
      !target ||
      !request.target.objectKey ||
      target.namespace !== world.org.slug ||
      target.space !== request.target.spaceId ||
      target.key !== request.target.objectKey
    )
      return;
  } else if (request.kind !== "Approval") return;
  const spaceId = request.target.spaceId || record.spaces[0]?.id;
  if (!spaceId) return;
  return {
    namespace: world.org.slug,
    spaceId,
    recordId: request.target.objectKey ?? spaceId,
    agentId: record.id,
    requestId: request.id,
    version: action.version,
    operation: action.operation,
    actorId,
  };
}

export function PeopleAgentsStory({
  mode: named,
  connect,
  openSpaces,
  phone: forcePhone = false,
  linked,
  refusals,
  myAgentsBand,
  myAgentsSetupLine,
  setupCardLine,
  agentRefusalEnd,
  widgets,
  paged,
}: StoryProps) {
  const t = useTranslations();
  const mode = pluginStates[named] ?? named;
  const suggestsPlugin = mode !== named;
  const codexPlugin = named.startsWith("plugin-codex-");
  const [pluginDismissed, setPluginDismissed] = useState(false);
  const webBase = useContext(FrameWebBase);
  const routedFrame = useRoutedSpaceFrame();
  const storySession = useSpaceStorySession();
  const standaloneAnswers = useStandaloneAgentAnswers(mode);
  const [destination, setDestination] = useSpaceStoryNavigation();
  const reader = useSpaceStoryReader();
  const signedIn = reader?.signedIn;
  const requestSession = useProvidedStorySession();
  const answerStore =
    requestSession && linked ? storySession : standaloneAnswers;
  const phone = useStoryPhone(forcePhone);
  const initial = rosterSample(mode).map((sample) => {
    const record =
      suggestsPlugin && sample.id === (codexPlugin ? cedar.id : moss.id)
        ? {
            ...sample,
            pluginRequest: codexPlugin ? codexPluginRequest : pluginRequest,
            pluginTool: codexPlugin
              ? ("codex" as const)
              : ("claude-code" as const),
          }
        : sample;
    const refusal = refusals?.[record.id];
    return refusal ? { ...record, refusal } : record;
  });
  const [ownRecords, setOwnRecords] = useState<readonly AgentRecord[]>(initial);
  const actorId = signedIn?.access.id ?? world.me.personal;
  const records = (linked?.records ?? ownRecords).map((record) => {
    const subject = acceptedAgentSubject(record, actorId);
    const answer = subject && answerStore.agentAnswers[agentAnswerKey(subject)];
    if (!answer || answer.until !== undefined) return record;
    return {
      ...record,
      status: "Working" as const,
      task: undefined,
      line: `${answer.outcome.verb} ${answer.outcome.answer}`,
    };
  });
  function setRecords(
    update: (records: readonly AgentRecord[]) => readonly AgentRecord[],
  ) {
    if (linked?.updateRecords) linked.updateRecords(update);
    else setOwnRecords(update);
  }
  const [history, setHistory] = useState<History[]>(
    mode === "disconnected" ? [historyItem(briar)] : [],
  );
  const [selection, setSelection] = useState<Selection>(() =>
    linked?.addressedAgent
      ? { kind: "agent", id: linked.addressedAgent }
      : startingSelection(mode, phone),
  );
  const [disconnect, setDisconnect] = useState<DisconnectPick | undefined>(() =>
    startingDisconnect(mode),
  );
  const [search, setSearch] = useState(
    mode === "no-match" ? "Unlisted agent" : "",
  );
  const [filters, setFilters] = useState<FilterSelections>(
    paged?.filters ?? {},
  );
  const [order, setOrder] = useState<AgentOrder>("attention");
  const [loaded, setLoaded] = useState(paged?.loaded ?? 0);
  const [next, setNext] = useState<"more" | "loading" | "failed" | "end">(
    paged?.next ?? "end",
  );
  const [state, setState] = useState<MyAgentsViewProps["state"]>(
    mode === "offline" ||
      mode === "offline-cached" ||
      mode === "loading" ||
      mode === "not-found" ||
      mode === "no-access"
      ? mode
      : "ready",
  );
  const [receipt, setReceipt] = useState("");
  const [theme, setTheme] = useState<"system" | "light" | "dark">("system");
  const [singleKeys, setSingleKeys] = useState(false);
  const personalOnly = mode === "personal-namespace";
  const storyOrganization =
    mode === "other-namespaces-personal" || personalOnly
      ? "personal"
      : world.org.slug;
  const organization =
    (routedFrame?.namespace &&
      matchRoute(routedFrame.namespace.href)?.params.namespace) ??
    storyOrganization;
  const [spaceId, setSpaceId] = useState(
    mode === "empty-account" ? "" : "crew",
  );
  const [joinName, setJoinName] = useState<string>();
  const [joinView, setJoinView] = useState<"prompt" | "connect">(
    mode === "join-prompt" || mode === "join-prompt-ready"
      ? "prompt"
      : "connect",
  );
  const [server, setServer] = useState(agentServer);
  const [toolId, setToolId] = useState<string | undefined>(() => {
    if (mode === "admin-waiting" || mode === "connect-claude")
      return "claude-app";
    if (mode === "connect-codex" || mode === "connect-codex-waiting")
      return "codex";
    if (
      mode === "connect-antigravity" ||
      mode === "connect-antigravity-waiting" ||
      mode === "antigravity-message-shown"
    )
      return "antigravity";
    if (mode === "connect-cursor") return "cursor";
    if (
      [
        "connect-tool",
        "connect-waiting",
        "connected",
        "connect-expired",
        "message-shown",
        "join-prompt",
      ].includes(mode)
    )
      return "claude-code";
  });
  const [connection, setConnection] = useState<ToolConnection>(() =>
    startingConnection(mode),
  );
  const [connected, setConnected] = useState(
    ![
      "no-agents",
      "empty-account",
      "connect-tool",
      "pick-tool",
      "connect-waiting",
      "connect-expired",
      "admin-waiting",
      "join-ready",
      "join-prompt-ready",
      "connect-codex",
      "connect-codex-waiting",
      "connect-antigravity",
      "connect-antigravity-waiting",
      "connect-cursor",
      "connect-claude",
    ].includes(mode),
  );
  const [connectedToolId, setConnectedToolId] = useState(
    codexPlugin
      ? "codex"
      : ["connected", "join-prompt", "message-shown"].includes(mode)
        ? "claude-code"
        : mode === "antigravity-message-shown"
          ? "antigravity"
          : "claude-app",
  );
  const viewer =
    mode === "viewer" ||
    mode === "viewer-detail" ||
    signedIn?.access.role === "Viewer";
  const canWrite = !viewer && (linked?.writable ?? true);
  const ownsOrganization = organization === world.org.slug;
  const showNamespaceCounts =
    !linked &&
    [
      "other-namespaces",
      "other-namespaces-personal",
      "other-namespaces-zero",
    ].includes(mode);
  const personalScope = currentPersonalSpace(storySession);
  const personalRecords =
    personalOnly || (showNamespaceCounts && mode !== "other-namespaces-zero")
      ? personalAgentRoster(personalScope)
      : [];
  const activeRecords = ownsOrganization ? records : personalRecords;
  const pagedMatches =
    paged &&
    sortAgents(
      matchingAgents(activeRecords, filters, search),
      order,
      formats("en").compare,
    );
  const pagedRecords = pagedMatches?.slice(0, loaded);
  const inPersonalSample =
    !ownsOrganization && (personalOnly || personalRecords.length > 0);
  const personalSpaces = personalScope.listed
    ? [{ ...personalScope.space, role: "Owner" }]
    : [];
  const personalSetupKey = `${personalScope.space.id}:${personalScope.holder.name}`;
  const joinConnected = personalOnly
    ? Boolean(storySession.setupConnected[personalSetupKey])
    : connected;
  function markConnected() {
    if (personalOnly)
      storySession.setSetupConnected((current) => ({
        ...current,
        [personalSetupKey]: true,
      }));
    else setConnected(true);
  }
  const noSpace = mode === "empty-account" || !ownsOrganization;
  const inJoinedSpace = ({ id }: { id: string }) =>
    !signedIn || routedFrame?.spaces.some((space) => space.id === id);
  const spaces = personalOnly
    ? personalSpaces
    : noSpace
      ? []
      : agentSpaces.filter(inJoinedSpace);
  const tools = joinTools(
    server,
    personalOnly ? personalSpaceNamespace : undefined,
  );
  const targets = personalOnly
    ? personalSpaces.map(({ id, name }) => ({
        id,
        name,
        prompt: personalSpaceJoinPrompt(
          { name },

          personalScope.code,
        ),
      }))
    : noSpace
      ? []
      : joinTargets(joinName).filter(inJoinedSpace);
  const target =
    targets.find(({ id }) => id === spaceId) ??
    targets[0] ??
    (mode === "empty-account"
      ? {
          ...namespaceTarget,
          prompt: `Please join ${namespace} with join_org of the Lorebay connection at ${agentServer}, then ask me what the first space is for.`,
        }
      : namespaceTarget);
  const mayJoin = (ownsOrganization || personalOnly) && canWrite;
  const subject =
    ownsOrganization && disconnect
      ? disconnectSubject(
          disconnect,
          records,
          world.org.slug,
          signedIn?.access.id ?? world.me.person,
          mode === "disconnect-private-goal",
        )
      : undefined;

  const acceptAgentAnswer = answerStore.acceptAgentAnswer;
  useEffect(() => {
    if (
      (requestSession && reader) ||
      (mode !== "answer-held" && mode !== "answered")
    )
      return;
    const subject = acceptedAgentSubject(larkRecord, actorId);
    if (!subject) return;
    acceptAgentAnswer(
      {
        subject,
        outcome: { verb: "Answered", answer: "Lead with what’s new" },
        optionId: "new",
      },
      mode === "answer-held",
      true,
    );
  }, [acceptAgentAnswer, actorId, mode, reader, requestSession]);

  function changeTool(id?: string) {
    setToolId(id);
    setConnection(joinConnected && id === connectedToolId ? "linked" : "ready");
  }

  function openJoin(view: "prompt" | "connect", record?: AgentRecord) {
    if (!mayJoin) return;
    setJoinName(view === "prompt" ? record?.name : undefined);
    if (record?.spaces[0]) setSpaceId(record.spaces[0].id);
    setJoinView(view);
    setToolId(view === "connect" ? record?.harness : undefined);
    setConnection("ready");
    setSelection({ kind: "join" });
  }

  function select(next: Selection) {
    if (!next && linked?.addressedAgent) {
      linked.onNavigate(routePath("my_agents"));
      return;
    }
    if (linked && next?.kind === "agent") {
      linked.onOpenAgent(next.id);
      return;
    }
    if (next?.kind === "join") openJoin("prompt");
    else setSelection(next);
  }

  function actionsFor(id: string): AgentActions | undefined {
    const record = records.find((item) => item.id === id);
    if (!record || !ownsOrganization) return;
    return {
      stopPrompt: stopPrompt(record),
      disconnect: () => {
        setDisconnect({ kind: "agent", recordId: id });
      },
      spaceRemovals: Object.fromEntries(
        record.spaces.map((space) => [
          space.id,
          () => {
            setDisconnect({ kind: "space", recordId: id, itemId: space.id });
          },
        ]),
      ),
      ...(!viewer && {
        followUpPrompt: followUpPrompt(record),
        renamePrompt: renamePrompt(record),
        addSpace: () => {
          openJoin("prompt", record);
        },
        reconnect: () => {
          openJoin("connect", record);
        },
        ...(mode === "details-served"
          ? {}
          : {
              toolDisconnects: Object.fromEntries(
                record.signsIn
                  .filter(
                    ({ sharedWith }) =>
                      sharedWith?.length || record.signsIn.length > 1,
                  )
                  .map((item) => [
                    item.id,
                    () => {
                      setDisconnect({
                        kind: item.sharedWith?.length ? "shared" : "sign-in",
                        recordId: id,
                        itemId: item.id,
                      });
                    },
                  ]),
              ),
            }),
      }),
    };
  }

  function acceptDisconnect() {
    if (
      !ownsOrganization ||
      !disconnect ||
      linked?.writable === false ||
      state === "offline" ||
      state === "offline-cached"
    )
      return;
    const record = records.find(({ id }) => id === disconnect.recordId);
    if (disconnect.kind === "all") {
      setHistory((previous) => [...records.map(historyItem), ...previous]);
      setRecords(() => []);
      setConnected(false);
      setReceipt(`Your agents were disconnected from ${namespace}.`);
    } else if (record && disconnect.kind === "agent") {
      setHistory((previous) => [historyItem(record), ...previous]);
      setRecords((current) => current.filter(({ id }) => id !== record.id));
      if (records.length === 1) setConnected(false);
      setReceipt(`${record.name} was disconnected from ${namespace}.`);
    } else if (record && disconnect.kind === "space") {
      const removed = record.spaces.find(({ id }) => id === disconnect.itemId);
      if (!removed) return;
      setRecords((current) =>
        current.map((item) => {
          if (item.id !== record.id) return item;
          return removeAgentSpace(item, removed.id);
        }),
      );
      setReceipt(`${record.name} was removed from ${removed.name}.`);
    } else if (record) {
      const tool = record.signsIn.find(({ id }) => id === disconnect.itemId);
      if (tool) {
        setRecords((current) =>
          current.map((item) => {
            if (item.id !== record.id && disconnect.kind !== "shared")
              return item;
            const removed = item.signsIn.find(({ id }) => id === tool.id);
            if (!removed) return item;
            const signsIn = item.signsIn.filter(({ id }) => id !== tool.id);
            return {
              ...item,
              signsIn,
              disconnectedTools: [
                { ...removed, disconnected: "disconnected by you, Nov 25" },
                ...(item.disconnectedTools ?? []),
              ],
              ...(signsIn.length
                ? {}
                : {
                    connection: "expired",
                    status: "Idle",
                    statusLabel: undefined,
                    line: `Reconnect in ${item.vendor}`,
                  }),
            };
          }),
        );
        setReceipt(`${tool.tool} was disconnected.`);
      }
    }
    setDisconnect(undefined);
    if (disconnect.kind === "agent" || disconnect.kind === "all") select(null);
  }

  const decisions: Record<string, AgentDecision> = {};
  const canAnswer = (id: string) => {
    if (!ownsOrganization || !canWrite) return false;
    const record = records.find(({ request }) => request?.id === id);
    if (!requestSession || !reader) {
      const subject =
        record &&
        (acceptedAgentSubject(record, actorId) ??
          acceptedAgentSubject(record, actorId, "Approved") ??
          acceptedAgentSubject(record, actorId, "Declined"));
      return (
        !!subject &&
        record.connection === "live" &&
        record.spaces.some(
          ({ id, role }) => id === subject.spaceId && role !== "Viewer",
        )
      );
    }
    return (
      !!record?.request &&
      record.connection === "live" &&
      record.spaces.some(
        ({ id, role }) =>
          id === record.request?.target.spaceId && role !== "Viewer",
      ) &&
      spaceRequestAuthority(requestSession, record.request, mode, reader).canAct
    );
  };
  for (const record of records) {
    const request = record.request;
    if (!request) continue;
    const subject =
      acceptedAgentSubject(record, actorId) ??
      acceptedAgentSubject(record, actorId, "Approved") ??
      acceptedAgentSubject(record, actorId, "Declined");
    const accepted =
      subject && answerStore.agentAnswers[agentAnswerKey(subject)];
    if (accepted) {
      decisions[request.id] = {
        outcome: accepted.outcome,
        undo:
          accepted.until !== undefined && accepted.optionId
            ? () => {
                if (answerStore.undoAgentAnswer(accepted))
                  setSelection({
                    kind: "request",
                    id: accepted.subject.requestId,
                  });
              }
            : undefined,
      };
    } else if (requestSession && reader) {
      const held = heldSpaceRequest(requestSession, request, reader.access);
      const outcome =
        savedSpaceRequest(requestSession, request) ?? held?.outcome;
      if (!outcome) continue;
      decisions[request.id] = {
        outcome,
        undo:
          held && canAnswer(request.id)
            ? () => {
                writeSpaceAnswer(requestSession, request, mode, reader);
              }
            : undefined,
      };
    }
  }
  const received = records.find((record) => {
    const subject = acceptedAgentSubject(record, actorId);
    const answer = subject && answerStore.agentAnswers[agentAnswerKey(subject)];
    return answer && answer.until === undefined;
  });
  const receivedId = received?.request?.id;
  const visibleSelection =
    selection?.kind === "request" && selection.id === receivedId
      ? null
      : selection;
  const frame = {
    ...sharedFrame,
    ...routedFrame,
  };
  function navigate(href: string, replace?: boolean) {
    if (linked) {
      linked.onNavigate(href);
      return;
    }
    const agentsPage =
      href.split(/[?#]/u, 1)[0] === personalSettingsLinks.agents;
    setDestination(agentsPage ? undefined : href, replace);
  }
  function navigateFromRoster(href: string) {
    navigate(
      showNamespaceCounts && ownsOrganization
        ? inDefaultOrganization(href)
        : href,
    );
  }

  const frameProps = {
    ...frame,
    namespace:
      routedFrame?.namespace ??
      (ownsOrganization
        ? frame.namespace
        : {
            id: personalSpaceNamespace.id,
            name: personalSpaceNamespace.name,
            person: personalSpaceNamespace.person,
            initial: world.me.initial,
            href: inPersonalSample
              ? personalSpaceNamespace.href
              : emptyPersonalHref,
          }),
    counts: ownsOrganization && !connect ? frame.counts : sampleCounts(0),
    searchGroups: ownsOrganization ? frame.searchGroups : [],
    spaceId: routedFrame?.spaceId,
    section: routedFrame?.section,
    breadcrumb: undefined,
    title: "Agents",
    spaces: inPersonalSample
      ? personalScope.listed
        ? [personalScope.space]
        : []
      : noSpace
        ? []
        : frame.spaces,
    singleKeyShortcuts: singleKeys,
    onSingleKeyShortcutsChange: setSingleKeys,
    appearance: routedFrame?.appearance ?? {
      value: theme,
      onValueChange: (next) => {
        setTheme(next);
        if (next === "system")
          document.documentElement.removeAttribute("data-theme");
        else document.documentElement.setAttribute("data-theme", next);
      },
    },
    scrollPhoneWorkspace: true,
    onNavigate: navigateFromRoster,
    onSignOut: () => {
      if (linked) setReceipt("Signed out.");
      else navigate(routePath("sign_in"));
    },
    onCreateSpace:
      !canWrite || !ownsOrganization
        ? undefined
        : () => {
            navigate(createSpaceHref);
          },
  } satisfies Omit<MyAgentsViewProps["frame"], "onSearchSelect">;
  const me = useSampleMe(
    { ...frameProps },
    {
      routed: Boolean(linked),
      rawFrame: !linked,
      origin: { phone, session: storySession },
    },
  );
  const elsewhere =
    !linked &&
    destination?.split(/[?#]/u, 1)[0] !== personalSettingsLinks.agents
      ? destination
      : undefined;
  if (elsewhere)
    return !ownsOrganization ? (
      <PersonalSpaceDestination
        href={elsewhere}

        phone={phone}
        session={storySession}
        navigate={navigate}
        onBack={() => {
          setDestination(undefined);
        }}
      />
    ) : (
      <SpaceStoryDestination
        readerState={mode}
        session={storySession}
        href={elsewhere}
        phone={phone}

        onBack={() => {
          setDestination(undefined);
        }}
        navigate={navigate}
      />
    );
  if (me.page) return me.page;

  const mountedFrame = mountedStoryFrame(
    withStorySearch(
      {
        ...me.frame,
        onNavigate: me.navigatePackage,
        onSearchSelect: (item) => {
          if (signedIn && item.id.startsWith("/")) me.navigatePackage(item.id);
          else setReceipt(`That goes to ${item.title}`);
        },
      },
      me.openRecord,
    ),
    webBase,
  );
  const view = (
    <MyAgentsView
      key={organization}
      frame={mountedFrame}
      namespace={
        ownsOrganization
          ? namespace
          : organization !== (signedIn?.personal ?? world.me.personal) &&
              routedFrame?.namespace
            ? routedFrame.namespace.name
            : personalSpaceNamespace.name
      }

      phone={phone}
      records={pagedRecords ?? activeRecords}
      page={
        pagedRecords && {
          total: activeRecords.length,
          filters: pagedFilters(activeRecords),
          continuation:
            next === "end" || !pagedMatches || loaded >= pagedMatches.length
              ? { kind: "end" }
              : {
                  kind: next,
                  onLoadMore: () => {
                    setNext("loading");
                    setTimeout(() => {
                      setLoaded(activeRecords.length);
                      setNext("end");
                    }, 800);
                  },
                },
        }
      }
      {...widgets}
      sponsoredCount={activeRecords.length}
      navigation={sampleNavigation(me.frame, mountedFrame.onNavigate, canWrite)}
      namespaceKind={ownsOrganization ? "org" : "personal"}
      username={signedIn?.personal ?? world.me.personal}
      personalAgents={
        ownsOrganization ? personalRecords.length : activeRecords.length
      }
      otherNamespaces={
        showNamespaceCounts
          ? storyNamespaceCounts(
              ownsOrganization ? world.org.slug : world.me.personal,
              records.length,
              personalRecords.length,
            )
          : undefined
      }
      spaces={
        inPersonalSample && !personalOnly
          ? personalRecords.flatMap(({ spaces }) => spaces)
          : spaces
      }
      state={ownsOrganization ? state : "ready"}
      selection={visibleSelection}
      onSelection={select}
      canAnswer={canAnswer}
      actionsFor={!linked ? actionsFor : undefined}
      decisions={ownsOrganization ? decisions : undefined}
      onDecision={(requestId, verb, answer, held, details) => {
        if (
          !ownsOrganization ||
          state === "offline" ||
          state === "offline-cached" ||
          !canWrite ||
          (signedIn &&
            !records.some(({ request }) => request?.id === requestId))
        )
          return;
        if (requestSession && reader) {
          const request = records.find(
            ({ request }) => request?.id === requestId,
          )?.request;
          if (request && canAnswer(requestId))
            writeSpaceAnswer(
              requestSession,
              request,
              mode,
              reader,
              { verb, answer },
              details,
            );
          return;
        }
        const record = records.find(({ request }) => request?.id === requestId);
        const subject = record && acceptedAgentSubject(record, actorId, verb);
        const optionId = details?.pickedOptionId;
        if (
          !subject ||
          !record.request ||
          !canAnswer(requestId) ||
          !answer.trim() ||
          (optionId &&
            !record.request.options?.some(
              (option) => option.id === optionId && option.label === answer,
            ))
        )
          return;
        acceptAgentAnswer(
          { subject, outcome: { verb, answer }, optionId },
          Boolean(held && optionId),
        );
      }}
      join={
        !mayJoin || (personalOnly && !targets.length)
          ? undefined
          : {
              targets,
              target,
              connected: joinConnected,
              connectedToolCode: joinConnected ? connectedToolId : undefined,
              connectedTool: joinConnected
                ? tools.find(({ id }) => id === connectedToolId)?.label
                : undefined,
              plugin:
                suggestsPlugin &&
                !pluginDismissed &&
                (connectedToolId === "claude-code" ||
                  connectedToolId === "codex")
                  ? {
                      request:
                        connectedToolId === "codex"
                          ? codexPluginRequest
                          : pluginRequest,
                      tool: connectedToolId,
                      onDismiss: () => {
                        setPluginDismissed(true);
                      },
                    }
                  : undefined,
              onTargetChange: setSpaceId,
              onConnect: () => {
                openJoin("connect");
              },
            }
      }
      joinFlow={
        mayJoin
          ? {
              title:
                mode === "empty-account"
                  ? t("web.agents.myAgents.setUpWithAgent")
                  : undefined,
              view: joinView,
              tools,
              tool: tools.find(({ id }) => id === toolId),
              connection,
              onToolChange: changeTool,
              onShowMessage: (id) => {
                setToolId(id);
                setConnection("shown");
              },
              onConnectStart: () => {
                setConnection("waiting");
              },
              onAdmin: () => {
                setConnection("admin");
              },
              onCheck: () => {
                if (connection === "expired") setConnection("ready");
                else {
                  setConnection("connected");
                  markConnected();
                  if (toolId) setConnectedToolId(toolId);
                }
              },
              onViewChange: setJoinView,
              server,
              ownServer: [agentServer, ""].includes(server.trim()),
              onServerChange: setServer,
            }
          : undefined
      }
      empty={
        connect
          ? { connect, createSpaceHref, openSpaces }
          : ownsOrganization
            ? {
                accountJoin: mode === "empty-account",
                createSpaceHref:
                  signedIn && !canWrite ? undefined : createSpaceHref,
                connectHref: routePath("my_agents"),
                goalHref: newGoalHref,
              }
            : personalOnly
              ? {
                  createSpaceHref: personalScope.listed
                    ? undefined
                    : personalSpaceNamespace.href,
                  connectHref: personalSettingsLinks.agents,
                  goalHref: routePath("goals", {
                    namespace: world.me.personal,
                    space: personalScope.record.slug,
                  }),
                }
              : undefined
      }
      history={
        ownsOrganization
          ? history.map((record) => ({
              ...record,
              bringBack: canWrite
                ? () => {
                    openJoin("prompt", record);
                  }
                : undefined,
            }))
          : undefined
      }
      historyOpen={mode === "disconnected"}
      onDisconnectAll={
        canWrite && ownsOrganization && mode !== "join-without-bulk"
          ? () => {
              setDisconnect({ kind: "all" });
            }
          : undefined
      }
      disconnect={
        subject
          ? {
              subject,
              onClose: () => {
                setDisconnect(undefined);
              },
              onConfirm: acceptDisconnect,
            }
          : undefined
      }
      viewerNote={
        viewer && ownsOrganization
          ? `Reads only: you’re a viewer in ${namespace}.`
          : undefined
      }
      filters={filters}
      onFilters={setFilters}
      search={search}
      onSearch={setSearch}
      order={order}
      onOrder={setOrder}
      receipt={
        ownsOrganization || personalOnly
          ? receipt ||
            (received ? `${received.name} received your answer.` : undefined)
          : undefined
      }
      onBack={() => {
        setState("ready");
      }}
      onRefresh={() => {
        setState("ready");
      }}
      myAgentsBand={myAgentsBand}
      myAgentsSetupLine={myAgentsSetupLine}
      setupCardLine={setupCardLine}
      agentRefusalEnd={agentRefusalEnd}
      readRetryPrompt={
        mode === "failed-and-blocked"
          ? () => Promise.resolve(retryAgentPrompt)
          : undefined
      }
      connectTools={tools.map(({ id, label }) => ({ id, label }))}
      showToolGrid={mode === "none-yet" || (mode === "no-agents" && !connect)}
      onChooseConnectTool={(id) => {
        setToolId(id);
        setJoinView("connect");
        setSelection({ kind: "join" });
      }}
      onDoneConnect={() => {
        setSelection(null);
      }}
    />
  );
  const framed = me.linksToMe(
    <AppFrame
      {...mountedFrame}
      area="agents"
      hideDesktopHeader
      phonePage={phone ? "full" : undefined}
    >
      {view}
    </AppFrame>,
  );
  return (
    <SpaceStoryLinks navigate={me.navigatePackage}>{framed}</SpaceStoryLinks>
  );
}
