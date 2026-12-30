"use client";

import type { Translate } from "@lorebay/ui/messages";
import { useFormats, type Formats } from "@lorebay/ui/format";
import {
  NamedOrderMotion,
  useNamedOrderMotion,
} from "../../../shell/list-motion";
import { namespaceName } from "../../../shell/namespace-name";
import { OverlayPresence } from "../../../shell/overlay-presence";
import { AgentFace, AgentRow, AgentStatus } from "@lorebay/ui/at-work-now";
import { AgentMark } from "@lorebay/ui/agent-mark";
import { AgentSpend, type AgentSpendProps } from "@lorebay/ui/agent-spend";
import {
  ConnectedTools,
  type ConnectedToolsProps,
} from "@lorebay/ui/connected-tools";
import { Button } from "@lorebay/ui/button";
import { Card } from "@lorebay/ui/card";
import { DialogTitle } from "@lorebay/ui/dialog";
import { Delayed } from "@lorebay/ui/delayed";
import { Dock } from "@lorebay/ui/dock";
import {
  FilterBar,
  type FilterField,
  type FilterSelections,
} from "@lorebay/ui/filter-bar";
import { HarnessLogo } from "@lorebay/ui/harness-logo";
import { IconButton } from "@lorebay/ui/icon-button";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import { Notice } from "@lorebay/ui/notice";
import {
  ReturnedAndFailed,
  type ReturnedAndFailedAgentProps,
} from "@lorebay/ui/returned-and-failed";
import { Link } from "@lorebay/ui/link";
import { OutcomeLine } from "@lorebay/ui/request-pane";
import { SearchField } from "@lorebay/ui/search-field";
import { SetupCard } from "@lorebay/ui/setup-card";
import { Skeleton } from "@lorebay/ui/skeleton";
import { SortControl } from "@lorebay/ui/sort-control";
import {
  createToaster,
  Toast,
  ToastClose,
  ToastProgress,
  ToastRegion,
  ToastTitle,
} from "@lorebay/ui/toast";
import { Tray, TrayHeader } from "@lorebay/ui/tray";
import { FrameOfflineNotice } from "../../../shell/frame-offline-notice";
import { Bot, Check, Ellipsis, Plus, Search } from "lucide-react";
import {
  useContext,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { isReleased } from "../../../capabilities";
import { filled } from "../../../slots";
import {
  allowedRouteHref,
  basedRouteHref,
  followRouteLink,
  routeIsVisible,
  type RouteNavigation,
} from "../../../shell/route-navigation";
import {
  FrameWebBase,
  PhoneWorkspaceFooter,
  type AppFrameProps,
} from "../../../shell/app-frame";
import { AddressStateView } from "../../../shell/not-found/address-state-view";
import { NoListMatches, OfflineNotice } from "../../../shell/state-view";
import {
  InlineDecision,
  InlineDecisionEvidence,
} from "../../spaces/requests/waiting-on-you/inline-decision";
import {
  shownTarget,
  type Decide,
  type Request,
} from "../../spaces/requests/request";
import { RequestTarget } from "../../spaces/requests/request-target";
import {
  DisconnectDialog,
  type DisconnectSelection,
} from "../disconnect/disconnect-dialog";
import {
  JoinCard,
  JoinFlow,
  PluginHint,
  type JoinCardProps,
  type JoinFlowProps,
} from "../join-prompt/join-view";
import { useTranslations } from "#translator";

import { AgentDetail, statusTones } from "./agent-detail";
import { AgentPane, type AgentPaneFocusReturn } from "./agent-pane";
import { FailedRecovery } from "./failed-recovery";
import { useBlockedTaskLabel } from "./agent-status-task";
import {
  agentToolFilterValue,
  connectionFor,
  groupFor,
  groups,
  matchingAgents,
  sortAgents,
  type AgentActions,
  type AgentDecision,
  type AgentOrder,
  type AgentRecord,
  type AgentSpace,
} from "./model";
import {
  AgentRosterMore,
  uniqueAgentRows,
  type AgentRosterPage,
} from "../roster-page";
import styles from "./my-agents-view.module.css";
import { AgentFocusedRequest, inlineAgentRequest } from "./agent-request";

type Selection =
  { kind: "agent" | "request"; id: string } | { kind: "join" } | null;
type Empty = {
  accountJoin?: boolean;
  createSpaceHref?: string;
  onCreateSpace?: () => void;
  /** The org's name, while it has a space the person in none may join. */
  openSpaces?: string;
  connectHref?: string;
  goalHref?: string;
  /** Connecting their AI, for a person in no space. */
  connect?: ReactNode;
};
export interface MyAgentsViewProps {
  frame: Omit<
    AppFrameProps,
    "children" | "area" | "hideDesktopHeader" | "phoneWorkspaceFooter"
  >;
  namespace: string;
  navigation: Pick<RouteNavigation, "namespace" | "permissions" | "spaces">;
  phone: boolean;
  /** With a page, the loaded records in server order for the current search and filters. */
  records: readonly AgentRecord[];
  unjoinedTools?: readonly {
    id: string;
    name: string;
    state: "live" | "unused";
  }[];
  page?: AgentRosterPage & {
    /** Authorized choices and known counts across the roster, independent of the loaded rows. */
    filters: readonly FilterField[];
  };
  sponsoredCount: number;
  personalAgents: number;
  namespaceKind: "personal" | "org";
  username?: string;
  otherNamespaces?: readonly { slug: string; name: string; count: number }[];
  agentSpend?: Omit<AgentSpendProps, "size">;
  connectedTools?: Omit<ConnectedToolsProps, "size">;
  returnedAndFailed?: Omit<ReturnedAndFailedAgentProps, "size">;
  spaces: readonly AgentSpace[];
  state?:
    | "ready"
    | "loading"
    | "offline"
    | "offline-cached"
    | "not-found"
    | "no-access";
  selection: Selection;
  onSelection: (selection: Selection) => void;
  canAnswer?: (requestId: string) => boolean;
  actionsFor?: (id: string) => AgentActions | undefined;
  decisions?: Readonly<Record<string, AgentDecision | undefined>>;
  onDecision?: (
    requestId: string,
    ...details: Parameters<Decide>
  ) => ReturnType<Decide>;
  join?: Omit<JoinCardProps, "namespace" | "phone" | "offline">;
  joinFlow?: Omit<
    JoinFlowProps,
    keyof JoinCardProps | "released" | "navigation" | "onClose" | "lifecycle"
  > &
    Partial<
      Omit<JoinCardProps, "namespace" | "phone" | "offline" | "onConnect">
    >;
  empty?: Empty;
  history?: readonly (AgentRecord & { historyLine: string })[];
  historyOpen?: boolean;
  onOpenHistory?: (record: AgentRecord) => void;
  onDisconnectAll?: () => void;
  disconnect?: DisconnectSelection;
  viewerNote?: string;
  filters: FilterSelections;
  onFilters: (filters: FilterSelections) => void;
  search: string;
  onSearch: (query: string) => void;
  order: AgentOrder;
  onOrder: (order: AgentOrder) => void;
  receipt?: ReactNode;
  onBack: () => void;
  onRefresh?: () => void;
  myAgentsBand?: ReactNode;
  myAgentsSetupLine?: ReactNode;
  agentRefusalEnd?: Readonly<Record<string, ReactNode>>;
  readRetryPrompt?: (agent: string, task: string) => Promise<string>;
  setupCardLine?: ReactNode;
}

function rowMeta(
  t: Translate,
  format: Formats,
  record: AgentRecord,
): string | undefined {
  const parts: string[] = [];
  if (record.spaces.length) {
    parts.push(
      format.list(
        record.spaces.map(({ name, role }) =>
          t("web.agents.myAgents.spaceWithRole", {
            name: `\u2068${name}\u2069`,
            role,
          }),
        ),
        "comma",
      ),
    );
  }
  if (record.privateSpaces) {
    parts.push(
      t("web.agents.myAgents.privateSpaces", { count: record.privateSpaces }),
    );
  }
  if (record.connectionLabel) parts.push(record.connectionLabel);
  return parts.length ? format.list(parts, "dot") : undefined;
}

function RosterRow({
  record,
  navigation,
  phone,
  directReadOnlyLine = false,
  selected,
  expandedRequest,
  requestOpen,
  openerId,
  onOpen,
  onDetails,
}: {
  record: AgentRecord;
  navigation: RouteNavigation;
  phone: boolean;
  directReadOnlyLine?: boolean;
  selected?: boolean;
  expandedRequest?: boolean;
  requestOpen?: boolean;
  openerId?: string;
  onOpen?: () => void;
  onDetails?: (trigger: HTMLElement) => void;
}) {
  const t = useTranslations();
  const format = useFormats();
  const blocked = useBlockedTaskLabel(record.blockingTask, navigation);
  const readOnly = record.connection === "read-only";
  const line =
    readOnly && !directReadOnlyLine
      ? record.line
        ? t("web.agents.myAgents.lastRead", { line: record.line })
        : t("web.agents.myAgents.nothingReadYet")
      : expandedRequest
        ? (record.task?.title ?? record.line)
        : record.line;
  return (
    <AgentRow
      variant="roster"
      agent={record}
      vendor={record.vendor}
      status={{
        label: record.statusLabel ?? record.status,
        tone: statusTones[record.status],
      }}
      linkedStatus={
        !phone && blocked ? <AgentStatus label={blocked} /> : undefined
      }
      line={line}
      meta={phone ? undefined : rowMeta(t, format, record)}
      sponsor={phone ? undefined : record.sponsor}
      activity={!phone && !readOnly ? record.activity : undefined}
      phone={phone}
      wrapLine={phone || readOnly}
      selected={selected}
      requestOpen={requestOpen}
      openerId={openerId}
      onOpen={onOpen}
      onDetails={onDetails}
    />
  );
}

function AgentSetup({
  namespace,
  setupSpace,
  phone,
  join,
  empty,
  offline,
  hasSpaces,
  viewerOnly,
  onJoin,
  onNavigate,
  setupLine,
  setupCardLine,
}: {
  namespace: string;
  setupSpace?: string;
  phone: boolean;
  join?: MyAgentsViewProps["join"];
  empty?: Empty;
  offline: boolean;
  hasSpaces: boolean;
  viewerOnly: boolean;
  onJoin: () => void;
  onNavigate: RouteNavigation["onNavigate"];
  setupLine?: ReactNode;
  setupCardLine?: ReactNode;
}) {
  const t = useTranslations();
  const section = useRef<HTMLElement>(null);
  const createSpaceLabel = empty?.openSpaces
    ? t("web.agents.myAgents.browseSpaces", {
        hasConnect: empty.connect ? "yes" : "no",
        name: `\u2068${empty.openSpaces}\u2069`,
      })
    : t("web.agents.myAgents.createSpace", {
        hasAction: join || empty?.connect ? "yes" : "no",
      });
  const createSpace =
    !offline &&
    (empty?.onCreateSpace && !empty.openSpaces ? (
      <Button
        className={styles.createSpace}
        variant="ghost"
        size={phone ? "touch" : "md"}
        onClick={empty.onCreateSpace}
      >
        {createSpaceLabel}
      </Button>
    ) : (
      empty?.createSpaceHref && (
        <Link
          href={empty.createSpaceHref}
          onClick={(event) => {
            if (empty.createSpaceHref)
              followRouteLink(event, empty.createSpaceHref, onNavigate);
          }}
        >
          {createSpaceLabel}
        </Link>
      )
    ));
  const lined = filled(setupLine);
  if (!lined && viewerOnly && hasSpaces)
    return (
      <>
        <Card className={styles.setupCard}>
          <h2>{t("web.agents.myAgents.noAgentsYet")}</h2>
          <p>
            {t("web.agents.myAgents.viewerOnlyLine", {
              namespace: `\u2068${namespace}\u2069`,
            })}
          </p>
        </Card>
        {join && (
          <JoinCard
            {...join}
            namespace={namespace}
            phone={phone}
            offline={offline}
            primary
          />
        )}
      </>
    );
  return (
    <section
      className={styles.setup}
      aria-label={t("web.agents.myAgents.setUpAgent")}
      ref={section}
      tabIndex={-1}
    >
      {lined ? (
        setupLine
      ) : join &&
        hasSpaces &&
        empty?.connectHref &&
        empty.goalHref &&
        !offline ? (
        <div className={styles.setupCardEnd}>
          <SetupCard
            step={join.connected ? "join" : "connect"}
            data={{
              tool: t("web.agents.myAgents.setupYourTool"),
              space: join.target.name,
              agent: t("web.agents.myAgents.setupYourAgent"),
            }}
            joinPrompt={join.target.prompt}
            loading={join.loading}
            loadingLabel={join.loadingLabel}
            error={join.error}
            retryLabel={join.retryLabel}
            onRetry={join.onRetry}
            connectHref={empty.connectHref}
            goalHref={empty.goalHref}
            onConnect={join.onConnect}
            setupCardLine={setupCardLine}
          />
        </div>
      ) : join && hasSpaces ? (
        <JoinCard
          {...join}
          namespace={namespace}
          phone={phone}
          offline={offline}
          primary
        />
      ) : hasSpaces ? (
        <div className={styles.setupCardEnd}>
          <SetupCard
            plain
            step="connect"
            data={{
              tool: t("web.agents.myAgents.setupYourTool"),
              space: setupSpace ?? namespace,
              agent: t("web.agents.myAgents.setupYourAgent"),
            }}
            setupCardLine={setupCardLine}
          />
        </div>
      ) : empty?.connect && !empty.accountJoin ? (
        <>
          {empty.connect}
          {createSpace}
        </>
      ) : (
        <Card className={styles.setupCard}>
          <h2>
            {!empty?.openSpaces &&
            (join || empty?.onCreateSpace || empty?.createSpaceHref)
              ? t("web.agents.myAgents.createFirstSpace")
              : t("web.agents.myAgents.noAgentsYet")}
          </h2>
          <p>{t("web.agents.myAgents.firstSpaceLine")}</p>
          <div className={styles.setupActions}>
            {join && (!offline || !empty?.accountJoin) && (
              <Button
                size={phone ? "touch" : "lg"}
                variant="primary"
                disabled={offline}
                onClick={onJoin}
              >
                {t("web.agents.myAgents.setUpWithAgent")}
              </Button>
            )}
            {createSpace}
          </div>
        </Card>
      )}
    </section>
  );
}

function AgentRequest({
  request,
  record,
  phone,
  navigation,
}: {
  request: Request;
  record: AgentRecord;
  phone: boolean;
  navigation: RouteNavigation;
}) {
  const t = useTranslations();
  if (!phone)
    return (
      <p className={styles.inlineQuestion} dir="auto">
        {request.question}
      </p>
    );
  const shown = shownTarget(request.target);
  const space = record.spaces.find(({ id }) => id === request.target.spaceId);
  return (
    <div className={styles.request}>
      <p className={styles.requestByline}>
        {record.harness ? (
          <>
            <AgentMark
              name={record.name}
              bareName={record.name}
              harness={record.harness}
              tone={record.tone}
              badge="corner"
              size="sm"
            />
            {` · ${request.age}`}
          </>
        ) : (
          t.rich("web.agents.myAgents.agentAsksAge", {
            name: record.name,
            age: request.age,
            v: (chunks) => <strong dir="auto">{chunks}</strong>,
          })
        )}
      </p>
      {(space || shown) && (
        <p className={styles.requestTarget}>
          {space && (shown ? `${space.name}\u00a0· ` : space.name)}
          {shown && (
            <RequestTarget
              target={request.target}
              navigation={
                inlineAgentRequest(request)
                  ? navigation
                  : { ...navigation, restrictedTo: [] }
              }
            />
          )}
        </p>
      )}
      <DialogTitle className={styles.question} render={<h2 />}>
        “<bdi>{request.question}</bdi>”
      </DialogTitle>
      {request.meanwhile && (
        <p className={styles.meanwhile}>
          {t.rich("web.agents.myAgents.meanwhileQuote", {
            text: request.meanwhile,
            v: (chunks) => <bdi>{chunks}</bdi>,
          })}
        </p>
      )}
    </div>
  );
}

function RosterDecision({
  record,
  phone,
  held,
  offline,
  canAnswer,
  onDecision,
  navigation,
}: {
  record: AgentRecord;
  phone: boolean;
  held?: AgentDecision;
  offline: boolean;
  canAnswer?: boolean;
  onDecision?: MyAgentsViewProps["onDecision"];
  navigation: RouteNavigation;
}) {
  const t = useTranslations();
  const region = useRef<HTMLDivElement>(null);
  const request = record.request;
  const onUndo =
    request?.kind === "Question" && canAnswer && !offline
      ? held?.undo
      : undefined;
  const undo = Boolean(onUndo);
  const wasHeld = useRef(undo);
  useLayoutEffect(() => {
    if (undo !== wasHeld.current) {
      region.current
        ?.querySelector<HTMLElement>(undo ? "[data-outcome] button" : "button")
        ?.focus({ preventScroll: true });
      wasHeld.current = undo;
    }
  }, [undo]);
  if (!request) return null;
  const outcome = held?.outcome;
  const inline = inlineAgentRequest(request);
  return (
    <div className={styles.decision} ref={region}>
      <InlineDecisionEvidence
        request={request}
        navigation={inline ? navigation : { ...navigation, restrictedTo: [] }}
      />
      {outcome ? (
        <div className={styles.outcome} data-phone={phone || undefined}>
          <Check size={18} aria-hidden="true" />
          <OutcomeLine
            className={styles.outcomeLine}
            words={
              outcome.message ??
              t("web.agents.myAgents.outcomeDot", {
                verb: outcome.verb.replaceAll(" ", "_"),
                fallback: outcome.verb,
                answer: outcome.answer,
              })
            }
            action={
              onUndo && { label: t("web.agents.myAgents.undo"), run: onUndo }
            }
          />
        </div>
      ) : inline ? (
        <InlineDecision
          request={inline}
          phone={phone}
          shortcuts={false}
          holdKeyboardPicks
          askerTint={record.decisionTint}
          onDecision={(...details) => {
            if (!offline && canAnswer)
              return onDecision?.(request.id, ...details);
          }}
          navigation={navigation}
          override={
            offline || !canAnswer || !onDecision ? (
              <p>
                {offline
                  ? t("web.agents.myAgents.reconnectToAnswer")
                  : t("web.agents.myAgents.canReadRequest")}
              </p>
            ) : undefined
          }
        />
      ) : (
        <AgentFocusedRequest
          request={request}
          navigation={navigation}
          phone={phone}
        />
      )}
    </div>
  );
}

export function MyAgentsView({
  frame,
  namespace,
  navigation: navigationInput,
  phone,
  records: suppliedRecords,
  page,
  sponsoredCount,
  personalAgents,
  namespaceKind,
  username,
  otherNamespaces,
  agentSpend,
  connectedTools,
  unjoinedTools,
  returnedAndFailed,
  spaces,
  state = "ready",
  selection,
  onSelection,
  canAnswer,
  decisions,
  onDecision,
  actionsFor,
  join,
  joinFlow,
  empty,
  history = [],
  historyOpen,
  onOpenHistory,
  onDisconnectAll,
  disconnect,
  viewerNote,
  filters,
  onFilters,
  search,
  onSearch,
  order,
  onOrder,
  receipt,
  onBack,
  onRefresh,
  myAgentsBand,
  myAgentsSetupLine,
  agentRefusalEnd,
  readRetryPrompt,
  setupCardLine,
}: MyAgentsViewProps) {
  const t = useTranslations();
  const webBase = useContext(FrameWebBase);
  const rosterHeading = useId();
  const format = useFormats();
  const rosterId = useId();
  const {
    list: orderList,
    intent: orderIntent,
    select: selectOrder,
  } = useNamedOrderMotion(order);
  const [searchOpen, setSearchOpen] = useState(false);
  const [more, setMore] = useState(false);
  const [controlsShown, setControlsShown] = useState(false);
  const [detailFocus, setDetailFocus] = useState<AgentPaneFocusReturn>();
  const [toaster] = useState(() => createToaster({ duration: 5000 }));
  const searchInput = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (!receipt) return;
    const id = toaster(receipt);
    return () => {
      toaster.dismiss(id);
    };
  }, [receipt, toaster]);
  const controls = useRef<HTMLDivElement>(null);
  const addAgentTrigger = useRef<HTMLButtonElement>(null);
  const connectTrigger = useRef<HTMLButtonElement>(null);
  const joinDock = useRef<HTMLDivElement>(null);
  const restoreJoinFocus = useRef<
    (() => HTMLElement | null | undefined) | undefined
  >(undefined);
  useEffect(() => {
    if (phone && searchOpen) searchInput.current?.focus();
  }, [phone, searchOpen]);
  useLayoutEffect(() => {
    const restore = restoreJoinFocus.current;
    if (selection || !restore) return;
    restoreJoinFocus.current = undefined;
    const frame = requestAnimationFrame(() =>
      restore()?.focus({ preventScroll: true }),
    );
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [selection]);

  function inFrame(content: ReactNode, footer?: ReactNode) {
    return (
      <>
        {content}
        {footer && <PhoneWorkspaceFooter>{footer}</PhoneWorkspaceFooter>}
      </>
    );
  }

  if (state === "not-found" || state === "no-access")
    return inFrame(
      <AddressStateView
        state={state === "not-found" ? "unknown" : state}
        onBack={onBack}
        phone={phone}
      />,
    );
  if (state === "offline")
    return inFrame(
      <AddressStateView
        state="offline"
        onRetry={onRefresh ?? onBack}
        phone={phone}
      />,
    );
  if (state === "loading")
    return inFrame(
      <section
        className={styles.workspace}
        data-phone={phone || undefined}
        aria-busy="true"
        aria-label={t("web.agents.myAgents.loading")}
      >
        <header className={styles.header}>
          <h1>{t("web.agents.myAgents.title")}</h1>
        </header>
        <Delayed className={styles.loading}>
          <Card className={styles.loadingRows}>
            {[54, 72, 61, 46, 67].map((width) => (
              <div className={styles.loadingRow} key={width}>
                <Skeleton className={styles.loadingTile} />
                <div className={styles.loadingWords}>
                  <Skeleton style={{ inlineSize: `${String(width)}%` }} />
                  <Skeleton />
                </div>
                <Skeleton />
              </div>
            ))}
          </Card>
          {!phone && (
            <Card className={styles.loadingAside}>
              <Skeleton />
              <Skeleton />
              <Skeleton shape="block" className={styles.loadingPrompt} />
              <Skeleton shape="block" className={styles.loadingButton} />
            </Card>
          )}
        </Delayed>
      </section>,
    );

  const offline = state === "offline-cached";
  const seen = page && new Set<string>();
  const records = seen
    ? uniqueAgentRows(suppliedRecords, seen)
    : suppliedRecords;
  const recent = seen ? uniqueAgentRows(history, seen) : history;
  const navigation: RouteNavigation = {
    ...navigationInput,
    released: frame.released,
    restrictedTo: frame.restrictedTo,
    onNavigate: frame.onNavigate,
  };
  const canOpenAgent = routeIsVisible(navigation, "agent");
  const myAgentsHref = basedRouteHref(webBase, "my_agents");
  const returnedWidget =
    isReleased("figures", frame.released) &&
    isReleased("returned_failed", frame.released)
      ? returnedAndFailed
      : undefined;
  const inboxHref = allowedRouteHref(
    webBase,
    navigation,
    frame.accountLinks?.personal.inbox ?? basedRouteHref(webBase, "inbox"),
    "inbox",
  );
  const namespaceLinks = !routeIsVisible(navigation, "my_agents")
    ? []
    : otherNamespaces !== undefined
      ? otherNamespaces.filter(({ count }) => count > 0)
      : namespaceKind === "org" && username && personalAgents > 0
        ? [
            {
              slug: username,
              name: namespaceName(t, {
                name: frame.viewer.name,
                person_name: frame.viewer.name,
              }),
              count: personalAgents,
            },
          ]
        : [];
  const showGroups = sponsoredCount >= 6;
  const narrowed =
    search.trim() !== "" ||
    Object.values(filters).some((values) => values.length);
  // The controls stay once shown, so clearing the last filter keeps its focus.
  if (page && narrowed && !controlsShown) setControlsShown(true);
  const showRosterControls =
    showGroups || Boolean(page && (narrowed || controlsShown));
  const rosterOrder = showRosterControls ? order : "name";
  const showSearch = searchOpen || search.trim() !== "";
  const visible = page
    ? showRosterControls
      ? records
      : sortAgents(records, "name", format.compare)
    : sortAgents(
        showGroups ? matchingAgents(records, filters, search) : records,
        rosterOrder,
        format.compare,
      );
  const shown =
    canOpenAgent && selection?.kind === "agent"
      ? records.find(({ id }) => id === selection.id)
      : undefined;
  const answer =
    selection?.kind === "request"
      ? records.find(({ request }) => request?.id === selection.id)
      : undefined;
  const waiting = records.find(
    ({ status, request }) =>
      status === "Waiting on you" && request && !decisions?.[request.id],
  );
  const total = page?.total ?? records.length;
  const noAgents =
    total === 0 &&
    (!page || (recent.length === 0 && page.continuation.kind === "end"));
  const size = phone ? "touch" : "lg";
  const grouped = showGroups && rosterOrder === "attention";
  const canJoinFromMore = Boolean(phone && waiting && join);
  const hasMore = total > 0 && Boolean(onDisconnectAll || canJoinFromMore);
  const joinCard = join && {
    ...join,
    namespace,
    phone,
    offline,
    connectButton: connectTrigger,
    onConnect: () => {
      restoreJoinFocus.current = () => connectTrigger.current;
      join.onConnect();
    },
  };
  const openJoin = (restore?: () => HTMLElement | null | undefined) => {
    restoreJoinFocus.current = restore;
    onSelection({ kind: "join" });
  };
  const close = () => {
    setDetailFocus(undefined);
    onSelection(null);
  };
  const groupLabel = (key: string) =>
    t("web.agents.myAgents.statusGroup", {
      group:
        key === "Waiting on you"
          ? "waiting"
          : key === "Failed or quiet"
            ? "attention"
            : key === "Working"
              ? "working"
              : "idle",
    });
  const statusCountCode = (value: string) =>
    value === "Waiting on you"
      ? "waitingGroup"
      : value === "Failed or quiet"
        ? "attentionGroup"
        : value === "Working"
          ? "working"
          : value === "Idle"
            ? "idle"
            : value;
  const blocks = page
    ? []
    : [
        {
          id: "status",
          label: t("web.agents.myAgents.statusFilter"),
          options: groups.map(({ key }) => ({
            value: key,
            label: groupLabel(key),
          })),
        },
        {
          id: "space",
          label: t("web.agents.myAgents.spaceFilter"),
          options: [
            ...spaces.map(({ id, name }) => ({ value: id, label: name })),
            ...(records.some(({ spaces }) => !spaces.length)
              ? [
                  {
                    value: "unassigned",
                    label: t("web.agents.myAgents.noSpaceYet"),
                  },
                ]
              : []),
          ],
        },
        {
          id: "tool",
          label: t("web.agents.myAgents.toolFilter"),
          options: [
            ...new Map(
              records.map((record) => [
                agentToolFilterValue(record),
                record.vendor,
              ]),
            ),
          ].map(([value, label]) => ({ value, label })),
        },
        {
          id: "connection",
          label: t("web.agents.myAgents.connectionFilter"),
          options: [
            {
              value: "live",
              label: t("web.agents.myAgents.connectionConnected"),
            },
            {
              value: "expired",
              label: t("web.agents.myAgents.needsSignIn"),
            },
            ...(records.some((record) => connectionFor(record) === "read-only")
              ? [
                  {
                    value: "read-only",
                    label: t("web.agents.myAgents.readsOnly"),
                  },
                ]
              : []),
          ],
        },
      ].map(({ id, label, options }) => ({
        id,
        label,
        options: options.map((option) => ({
          ...option,
          count: matchingAgents(records, { [id]: [option.value] }, "").length,
        })),
      }));
  const rawStatusOptions = (page?.filters ?? blocks).find(
    ({ id }) => id === "status",
  )?.options;
  const statusOptions = rawStatusOptions
    ? (() => {
        const working = rawStatusOptions.filter(
          ({ value }) => value === "waiting_on" || value === "blocked",
        );
        if (!working.length) {
          return rawStatusOptions.map((option) => ({
            ...option,
            filterValues: [option.value],
          }));
        }
        return rawStatusOptions.flatMap((option) => {
          if (working.includes(option)) return [];
          if (option.value === "working") {
            const count =
              option.count !== undefined ||
              working.some(({ count }) => count !== undefined)
                ? working.reduce(
                    (sum, entry) => sum + (entry.count ?? 0),
                    option.count ?? 0,
                  )
                : undefined;
            return [
              {
                ...option,
                count,
                filterValues: [...working.map(({ value }) => value), "working"],
              },
            ];
          }
          return [{ ...option, filterValues: [option.value] }];
        });
      })()
    : undefined;

  function decisionFor(record: AgentRecord) {
    const request = record.request;
    if (!request) return null;
    return (
      <RosterDecision
        key={request.id}
        record={record}
        phone={phone}
        held={decisions?.[request.id]}
        canAnswer={canAnswer?.(request.id)}
        onDecision={onDecision}
        navigation={navigation}
        offline={offline}
      />
    );
  }

  function renderRows(items: readonly AgentRecord[]) {
    return items.map((record) => {
      const request = record.request;
      const answered = request && decisions?.[request.id];
      const current = answer?.id === record.id;
      const undo = request?.kind === "Question" ? answered?.undo : undefined;
      const opensRequest =
        request && ((record.status === "Waiting on you" && !answered) || undo);
      const openerId = `${rosterId}-${record.id}`;
      const openDetails = (trigger?: HTMLElement) => {
        if (!canOpenAgent) return;
        setDetailFocus(trigger ? { trigger, fallbackId: openerId } : undefined);
        onSelection({ kind: "agent", id: record.id });
      };
      const disconnectAction = actionsFor?.(record.id)?.disconnect;
      const row = (
        <RosterRow
          record={record}
          navigation={navigation}
          phone={phone}
          directReadOnlyLine={Boolean(page)}
          expandedRequest={!phone && (current || Boolean(undo))}
          selected={current || shown?.id === record.id}
          requestOpen={opensRequest ? current : undefined}
          openerId={openerId}
          onDetails={
            !phone && opensRequest && canOpenAgent ? openDetails : undefined
          }
          onOpen={
            opensRequest || canOpenAgent
              ? () => {
                  if (current) close();
                  else if (opensRequest)
                    onSelection({ kind: "request", id: request.id });
                  else openDetails();
                }
              : undefined
          }
        />
      );
      return (
        <li key={`agent:${record.id}`} data-roster-row>
          {disconnectAction && !(phone && canOpenAgent) ? (
            <div className={styles.rowShell}>
              {row}
              <Menu presentation={phone ? "sheet" : "popover"}>
                <MenuTrigger
                  render={
                    <IconButton
                      className={styles.rowMenu}
                      icon={Ellipsis}
                      label={t("web.agents.myAgents.moreActionsFor", {
                        name: `\u2068${record.name}\u2069`,
                      })}
                      disabled={offline}
                    />
                  }
                />
                <MenuContent align="end">
                  <MenuItem disabled={offline} onSelect={disconnectAction}>
                    {t.rich("web.agents.myAgents.disconnectAction", {
                      name: record.name,
                      v: (chunks) => <bdi>{chunks}</bdi>,
                    })}
                  </MenuItem>
                </MenuContent>
              </Menu>
            </div>
          ) : (
            row
          )}
          {(record.failedTask || record.refusal) && (
            <div className={styles.failedRecovery}>
              {record.failedTask && (
                <FailedRecovery
                  key={record.failedTask.id}
                  task={record.failedTask}
                  navigation={navigation}
                  phone={phone}
                  offline={offline}
                  readPrompt={
                    canOpenAgent && readRetryPrompt
                      ? (task) => readRetryPrompt(record.id, task)
                      : undefined
                  }
                />
              )}
              {record.refusal && (
                <>
                  <p>{record.refusal}</p>
                  {agentRefusalEnd?.[record.id]}
                </>
              )}
            </div>
          )}
          {record.pluginRequest && (
            <div className={styles.pluginHint}>
              <PluginHint
                request={record.pluginRequest}
                tool={record.pluginTool}
                phone={phone}
                offline={offline}
              />
            </div>
          )}
          {((!phone && current) || (undo && (!phone || !current))) &&
            request && (
              <div className={styles.answers}>
                {!phone && (
                  <AgentRequest
                    request={request}
                    record={record}
                    phone={false}
                    navigation={navigation}
                  />
                )}
                {decisionFor(record)}
              </div>
            )}
        </li>
      );
    });
  }

  const rosterRows =
    grouped && page
      ? visible.flatMap((record, index) => {
          const group = groupFor(record.status);
          const previous = visible[index - 1];
          const rows = renderRows([record]);
          if (!group || (previous && groupFor(previous.status) === group))
            return rows;
          return [
            <li key={`group:${record.id}`} className={styles.groupHeading}>
              <h3>{groupLabel(group.key)}</h3>
            </li>,
            ...rows,
          ];
        })
      : grouped
        ? groups.flatMap(({ key, statuses }) => {
            const items = visible.filter(({ status }) =>
              (statuses as readonly string[]).includes(status),
            );
            return items.length
              ? [
                  <li key={`group:${key}`} className={styles.groupHeading}>
                    <h3>
                      {groupLabel(key)}
                      <small>{items.length}</small>
                    </h3>
                  </li>,
                  ...renderRows(items),
                ]
              : [];
          })
        : renderRows(visible);

  function focusControls() {
    (
      searchInput.current ??
      controls.current?.querySelector<HTMLElement>("button")
    )?.focus();
  }

  const searchControl = (
    <SearchField
      data-section-search=""
      label={t("web.agents.myAgents.searchAgents")}
      placeholder={t("web.agents.myAgents.searchAgents")}
      value={search}
      inputRef={searchInput}
      onValueChange={onSearch}
      onFocus={({ target }) => {
        // Clearing the text must not take the focused field away.
        if (phone && target === searchInput.current) setSearchOpen(true);
      }}
      className={styles.search}
    />
  );
  const sortControl = (
    <SortControl
      value={order}
      options={[
        { value: "attention", label: t("web.agents.myAgents.sortAttention") },
        { value: "name", label: t("web.agents.myAgents.sortName") },
      ]}
      onValueChange={(value) => {
        if (value === "attention" || value === "name") {
          selectOrder(value);
          onOrder(value);
        }
      }}
      size={phone ? "phone" : "sm"}
      presentation={phone ? "sheet" : "popover"}
    />
  );

  const filterProps = {
    fields: page?.filters ?? blocks,
    value: filters,
    onValueChange: onFilters,
    getResultCount: page
      ? undefined
      : (draft: FilterSelections) =>
          matchingAgents(records, draft, search).length,
    labels: {
      results: (count: number) =>
        t("web.agents.myAgents.agentCount", { count }),
    },
  };

  const joinFlowTarget = joinFlow?.target ?? join?.target;
  const joinFlowProps =
    selection?.kind === "join" && joinFlow && joinFlowTarget
      ? {
          ...join,
          ...joinFlow,
          namespace,
          phone,
          offline,
          targets: joinFlow.targets ?? join?.targets ?? [],
          target: joinFlowTarget,
          connected: joinFlow.connected ?? join?.connected ?? false,
          onTargetChange:
            joinFlow.onTargetChange ??
            join?.onTargetChange ??
            (() => undefined),
          onConnect: join?.onConnect ?? (() => undefined),
          released: frame.released,
          navigation,
          onClose: close,
        }
      : undefined;
  const pane = shown ? (
    <AgentDetail
      key={shown.id}
      record={shown}
      navigation={navigation}
      actions={actionsFor?.(shown.id)}

      phone={phone}
      viewerNote={viewerNote}
      offline={offline}
      focusReturn={
        detailFocus?.fallbackId === `${rosterId}-${shown.id}`
          ? detailFocus
          : undefined
      }
      onClose={close}
    />
  ) : !phone &&
    answer?.request &&
    !visible.some(({ id }) => id === answer.id) ? (
    <AgentPane
      variant="request"
      title={answer.request.question}
      onClose={close}
      actions={decisionFor(answer)}
    >
      <p className={styles.requestTarget}>
        {t.rich("web.agents.myAgents.agentAsksAge", {
          name: answer.name,
          age: answer.request.age,
          v: (chunks) => <bdi>{chunks}</bdi>,
        })}
        {shownTarget(answer.request.target) && (
          <>
            {"\u00a0· "}
            <RequestTarget
              target={answer.request.target}
              navigation={
                inlineAgentRequest(answer.request)
                  ? navigation
                  : { ...navigation, restrictedTo: [] }
              }
            />
          </>
        )}
      </p>
      {answer.request.meanwhile && (
        <p className={styles.meanwhile}>
          {t.rich("web.agents.myAgents.meanwhileQuote", {
            text: answer.request.meanwhile,
            v: (chunks) => <bdi>{chunks}</bdi>,
          })}
        </p>
      )}
    </AgentPane>
  ) : null;

  const dock =
    !phone ||
    noAgents ||
    selection ||
    !(waiting || (join && !offline)) ? null : (
      <div ref={joinDock}>
        <Dock
          variant="compact"
          action={{
            id: waiting?.request?.id ?? "join",
            title:
              waiting?.request?.question ??
              t("web.agents.myAgents.joinFromChat"),
            actor: waiting && <AgentFace agent={waiting} size="compact" />,
            short: waiting ? (
              <span>
                {waiting.name}{" "}
                {waiting.harness && (
                  <HarnessLogo
                    harness={waiting.harness}
                    namedBy={waiting.name}
                    presentation="nested"
                  />
                )}
              </span>
            ) : (
              t("web.agents.myAgents.joinFromChat")
            ),
            heading: waiting
              ? t("web.agents.myAgents.waitingOnYou")
              : t("web.agents.myAgents.joinFromChat"),
            subtitle: waiting ? t("web.agents.myAgents.waitingOnYou") : "",
            openLabel: waiting
              ? t("web.agents.myAgents.review")
              : t("web.agents.myAgents.copyJoinPrompt"),
            openDirect: () => {
              if (waiting?.request)
                onSelection({ kind: "request", id: waiting.request.id });
              else openJoin(() => joinDock.current?.querySelector("button"));
            },
            actions: null,
          }}
        />
      </div>
    );

  const hasAside = !phone && Boolean(pane);
  const viewerOnly =
    Boolean(viewerNote) ||
    (spaces.length > 0 &&
      spaces.every((space) =>
        space.roleCode
          ? space.roleCode === "viewer"
          : space.role.toLowerCase() === "viewer",
      ));
  const setupSpace = spaces.find((space) =>
    space.roleCode
      ? space.roleCode !== "viewer"
      : space.role.toLowerCase() !== "viewer",
  )?.name;
  const setupConnectHref = allowedRouteHref(
    webBase,
    navigation,
    empty?.connectHref,
    "connector",
  );
  const setupGoalHref = allowedRouteHref(webBase, navigation, empty?.goalHref, [
    "goals",
    "goal",
  ]);
  const setupShowsJoinCard =
    noAgents &&
    spaces.length > 0 &&
    !filled(myAgentsSetupLine) &&
    (viewerOnly || !setupConnectHref || !setupGoalHref || offline);
  const shownJoinTool =
    join?.connected &&
    join.connectedToolCode &&
    join.connectedToolCode !== "other" &&
    join.target.prompt &&
    !join.loading &&
    !join.error &&
    setupShowsJoinCard
      ? join.connectedTool
      : undefined;

  return inFrame(
    <section
      className={styles.workspace}
      data-empty={(noAgents && !pane) || undefined}
      data-page-column={noAgents && !pane ? "reading" : undefined}
      data-single={!hasAside || undefined}
      data-phone={phone || undefined}
      data-grouped-roster={showGroups || undefined}
      aria-label={t("web.agents.myAgents.title")}
    >
      <header className={styles.header}>
        <div className={styles.titleLine}>
          <h1 tabIndex={-1}>{t("web.agents.myAgents.title")}</h1>
          {total > 0 && (
            <span>{t("web.agents.myAgents.agentCount", { count: total })}</span>
          )}
        </div>
        <div className={styles.headerActions}>
          {showRosterControls && phone && (
            <IconButton
              data-section-search=""
              label={t("web.agents.myAgents.searchAgents")}
              icon={Search}
              aria-expanded={showSearch}
              onClick={() => {
                if (showSearch) onSearch("");
                setSearchOpen(!showSearch);
              }}
            />
          )}
          {hasMore && (
            <IconButton
              label={t("web.agents.myAgents.moreAgentActions")}
              icon={Ellipsis}
              aria-expanded={more}
              onClick={() => {
                setMore(!more);
              }}
            />
          )}
          {!phone && !noAgents && joinCard && (
            <Button
              ref={addAgentTrigger}
              leadingIcon={Plus}
              variant={answer?.request ? "secondary" : "primary"}
              size="md"
              disabled={offline}
              onClick={() => {
                openJoin(() => addAgentTrigger.current);
              }}
            >
              {t("web.agents.myAgents.addAgent")}
            </Button>
          )}
        </div>
      </header>
      {offline ? (
        <div className={styles.notice}>
          <OfflineNotice onRetry={onRefresh} />
        </div>
      ) : (
        <FrameOfflineNotice />
      )}
      <div className={styles.main}>
        {more && hasMore && (
          <div className={styles.more}>
            {canJoinFromMore && (
              <Button
                size={size}
                disabled={offline}
                onClick={(event) => {
                  const trigger = event.currentTarget;
                  openJoin(() => trigger);
                }}
              >
                {t("web.agents.myAgents.copyJoinPrompt")}
              </Button>
            )}
            {onDisconnectAll && (
              <Button
                size={size}
                variant="ghost"
                disabled={offline}
                onClick={() => {
                  setMore(false);
                  onDisconnectAll();
                }}
              >
                {t.rich("web.agents.myAgents.disconnectAllIn", {
                  namespace,
                  v: (chunks) => <bdi>{chunks}</bdi>,
                })}
              </Button>
            )}
          </div>
        )}
        {viewerNote && !(phone && shown) && (
          <p className={styles.note}>{viewerNote}</p>
        )}
        {namespaceLinks.map(({ slug, name, count }) => {
          if (!myAgentsHref) return null;
          const href = `${myAgentsHref}?${new URLSearchParams({ namespace: slug })}`;
          return (
            <p key={slug}>
              <Link
                href={href}
                onClick={(event) => {
                  followRouteLink(event, href, frame.onNavigate);
                }}
              >
                {t.rich("web.agents.myAgents.moreAgentsIn", {
                  count,
                  name,
                  v: (chunks) => <bdi>{chunks}</bdi>,
                })}
                {" "}
                <span aria-hidden="true">›</span>
              </Link>
            </p>
          );
        })}
        {noAgents && frame.counts.waiting > 0 && inboxHref && (
          <p>
            {t("web.agents.myAgents.waitingCount", {
              count: frame.counts.waiting,
            })}
            {"\u00a0· "}
            <Link
              href={inboxHref}
              onClick={(event) => {
                followRouteLink(event, inboxHref, frame.onNavigate);
              }}
            >
              {t("web.agents.myAgents.open")}
            </Link>
          </p>
        )}
        {unjoinedTools
          ?.filter(
            ({ name, state }) => state !== "live" || name !== shownJoinTool,
          )
          .map(({ id, name, state }) => (
            <Notice key={id}>
              {t("web.agents.myAgents.connectedWithoutAgent", {
                tool: `\u2068${name}\u2069`,
                state,
              })}
            </Notice>
          ))}
        {noAgents ? (
          <AgentSetup
            namespace={namespace}
            setupSpace={setupSpace}
            phone={phone}
            empty={
              empty && {
                connect: empty.connect,
                openSpaces: empty.openSpaces,
                createSpaceHref: allowedRouteHref(
                  webBase,
                  navigation,
                  empty.createSpaceHref,
                  "namespace",
                ),
                onCreateSpace: empty.onCreateSpace,
                connectHref: setupConnectHref,
                goalHref: setupGoalHref,
              }
            }
            join={join}
            offline={offline}
            hasSpaces={spaces.length > 0}
            viewerOnly={viewerOnly}
            onJoin={openJoin}
            onNavigate={frame.onNavigate}
            setupLine={myAgentsSetupLine}
            setupCardLine={setupCardLine}
          />
        ) : (
          <>
            {showRosterControls && (
              <div className={styles.filters}>
                {phone && showSearch && searchControl}
                <div ref={controls} className={styles.controls}>
                  {phone ? (
                    <>
                      <FilterBar
                        {...filterProps}
                        variant="staged"
                        className={styles.phoneFilters}
                      />
                      {sortControl}
                    </>
                  ) : (
                    <>
                      {searchControl}
                      <FilterBar {...filterProps} className={styles.menus}>
                        {sortControl}
                      </FilterBar>
                    </>
                  )}
                </div>
                {!!statusOptions?.length && (
                  <div
                    className={styles.counts}
                    aria-label={t("web.agents.myAgents.agentCountsByStatus")}
                  >
                    {statusOptions.map(
                      ({ value, label = value, count, filterValues }) => {
                        const selected = filterValues.some(
                          (key) => filters.status?.includes(key) ?? false,
                        );
                        if (count === 0 && !selected) return null;
                        const statusLabel = t(
                          "web.agents.myAgents.statusCountLabel",
                          { status: statusCountCode(value) },
                        );
                        return (
                          <Button
                            key={value}
                            className={styles.countButton}
                            size={size}
                            aria-pressed={selected}
                            onClick={() => {
                              const filterSet = new Set(filterValues);
                              onFilters({
                                ...filters,
                                status: selected
                                  ? (filters.status ?? []).filter(
                                      (key) => !filterSet.has(key),
                                    )
                                  : filterValues,
                              });
                            }}
                          >
                            <span
                              className={styles.countChip}
                              dir="auto"
                              data-mark={value}
                            >
                              {count === undefined
                                ? label
                                : t("web.agents.myAgents.statusChipCount", {
                                    count,
                                    label: statusLabel,
                                  })}
                            </span>
                          </Button>
                        );
                      },
                    )}
                  </div>
                )}
              </div>
            )}
            <Tray aria-labelledby={rosterHeading} className={styles.roster}>
              <TrayHeader
                icon={Bot}
                heading={
                  <h2 id={rosterHeading}>
                    {t.rich("web.agents.myAgents.agentsIn", {
                      namespace,
                      v: (chunks) => <bdi>{chunks}</bdi>,
                    })}
                  </h2>
                }
              />
              <NamedOrderMotion
                list={orderList}
                intent={orderIntent}
                order={rosterOrder}
                query={search}
                filters={filters}
                rowSelector="[data-roster-row]"
              >
                <Card ref={orderList} className={styles.rosterSheet}>
                  {!visible.length ? (
                    <div className={styles.rosterNote}>
                      {page && page.continuation.kind !== "end" ? (
                        <p role="status">
                          {t("web.agents.myAgents.noneSoFar")}
                        </p>
                      ) : narrowed ? (
                        <NoListMatches
                          message={t("web.agents.myAgents.noMatch")}
                          onClear={() => {
                            focusControls();
                            onSearch("");
                            onFilters({});
                          }}
                        />
                      ) : (
                        <p role="status">
                          {t("web.agents.myAgents.noCurrentAgents")}
                        </p>
                      )}
                    </div>
                  ) : (
                    <ul className={styles.list} role="list">
                      {rosterRows}
                    </ul>
                  )}
                </Card>
              </NamedOrderMotion>
            </Tray>
          </>
        )}
        {recent.length > 0 && (
          <details className={styles.history} open={historyOpen || undefined}>
            <summary>
              {page
                ? t("web.agents.myAgents.disconnectedLast30Days")
                : t("web.agents.myAgents.disconnectedLast30DaysCount", {
                    count: recent.length,
                  })}
            </summary>
            <Card className={styles.rosterSheet}>
              <ul className={styles.list}>
                {recent.map((record) => {
                  const opensHistory =
                    canOpenAgent &&
                    onOpenHistory &&
                    (phone || !record.bringBack);
                  return (
                    <li key={record.id}>
                      <AgentRow
                        variant="roster"
                        agent={record}
                        line={record.historyLine}
                        meta={
                          phone || page ? undefined : rowMeta(t, format, record)
                        }
                        phone={phone}
                        wrapLine={phone}
                        onOpen={
                          opensHistory
                            ? () => {
                                onOpenHistory(record);
                              }
                            : undefined
                        }
                        action={
                          record.bringBack && !opensHistory ? (
                            <Button
                              size="sm"
                              disabled={offline}
                              onClick={record.bringBack}
                            >
                              {t.rich("web.agents.myAgents.bringBack", {
                                name: record.name,
                                v: (chunks) => <bdi>{chunks}</bdi>,
                              })}
                            </Button>
                          ) : undefined
                        }
                      />
                    </li>
                  );
                })}
              </ul>
            </Card>
          </details>
        )}
        {page && !noAgents && (
          <AgentRosterMore
            key={JSON.stringify([search, filters])}
            continuation={page.continuation}
            narrowed={narrowed}
            empty={visible.length === 0 && recent.length === 0}
            onNoMatch={focusControls}
          />
        )}
      </div>
      {!phone && pane && (
        <aside
          className={styles.aside}
          aria-label={
            shown
              ? t("web.agents.myAgents.agentDetails")
              : t("web.agents.myAgents.agentRequest")
          }
        >
          {pane}
        </aside>
      )}
      {(filled(myAgentsBand) ||
        agentSpend ||
        connectedTools ||
        returnedWidget) && (
        <div className={styles.widgetBand}>
          {myAgentsBand}
          {agentSpend && (
            <AgentSpend {...agentSpend} size={phone ? "phone" : "M"} />
          )}
          {connectedTools && (
            <ConnectedTools {...connectedTools} size={phone ? "phone" : "S"} />
          )}
          {returnedWidget && (
            <ReturnedAndFailed
              {...returnedWidget}
              size={phone ? "phone" : "M"}
            />
          )}
        </div>
      )}
      {phone && answer?.request && (
        <AgentPane
          phone
          title={answer.request.question}
          variant="request"
          onClose={close}
          actions={decisionFor(answer)}
        >
          <AgentRequest
            request={answer.request}
            record={answer}
            phone
            navigation={navigation}
          />
          {canOpenAgent && (
            <Button
              variant="ghost"
              size="touch"
              onClick={() => {
                onSelection({ kind: "agent", id: answer.id });
              }}
            >
              {t("web.agents.myAgents.agentDetails")}
            </Button>
          )}
        </AgentPane>
      )}
      {phone && pane}
      <OverlayPresence selection={joinFlowProps}>
        {(flow, lifecycle) => (
          <JoinFlow {...flow} overlay lifecycle={lifecycle} />
        )}
      </OverlayPresence>
      <DisconnectDialog
        selection={disconnect}
        phone={phone}
        offline={offline}
        navigation={navigation}
      />
      <ToastRegion
        toaster={toaster}
        variant={phone ? "phone" : undefined}
        className={styles.toastRegion}
        aria-label={t("web.agents.myAgents.agentUpdates")}
      >
        {() => (
          <Toast>
            <ToastTitle />
            <ToastClose aria-label={t("web.agents.myAgents.dismiss")} />
            <ToastProgress />
          </Toast>
        )}
      </ToastRegion>
    </section>,
    dock,
  );
}
