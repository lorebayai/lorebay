"use client";

import { useFormats } from "@lorebay/ui/format";
import {
  NamedOrderMotion,
  useNamedOrderMotion,
} from "../../../shell/list-motion";
import { namespaceName } from "../../../shell/namespace-name";
import { AgentFace, AgentRow, AgentStatus } from "@lorebay/ui/at-work-now";
import { AgentSpend, type AgentSpendProps } from "@lorebay/ui/agent-spend";
import {
  ConnectedTools,
  type ConnectedToolsProps,
} from "@lorebay/ui/connected-tools";
import { Button } from "@lorebay/ui/button";
import { Card } from "@lorebay/ui/card";
import { Delayed } from "@lorebay/ui/delayed";
import {
  DisplayMenu,
  useDisplayChoice,
  type DisplayMenuProps,
} from "@lorebay/ui/display-menu";
import { EmptyState } from "@lorebay/ui/empty-state";
import {
  FilterBar,
  type FilterField,
  type FilterSelections,
} from "@lorebay/ui/filter-bar";
import { Icon } from "@lorebay/ui/icon";
import { IconButton } from "@lorebay/ui/icon-button";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import { Notice } from "@lorebay/ui/notice";
import { PhoneSheet, PhoneSheetContent } from "@lorebay/ui/phone-sheet";
import {
  ReturnedAndFailed,
  type ReturnedAndFailedAgentProps,
} from "@lorebay/ui/returned-and-failed";
import { Link } from "@lorebay/ui/link";
import { OutcomeLine } from "@lorebay/ui/request-pane";
import { SearchField } from "@lorebay/ui/search-field";
import { Skeleton } from "@lorebay/ui/skeleton";
import {
  createToaster,
  Toast,
  ToastClose,
  ToastProgress,
  ToastRegion,
  ToastTitle,
} from "@lorebay/ui/toast";
import { Receipt } from "@lorebay/ui/waiting-card";
import { FrameOfflineNotice } from "../../../shell/frame-offline-notice";
import { ArrowLeft, Check, ChevronRight, Ellipsis, Search } from "lucide-react";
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
import { FrameWebBase, type AppFrameProps } from "../../../shell/app-frame";
import {
  ActionDialog,
  DialogCancel,
  DialogDone,
} from "../../../shell/dialog-parts";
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
import { ConnectAgentPage } from "../join-prompt/connect-agent-page";
import {
  PluginHint,
  type JoinCardProps,
  type JoinFlowProps,
} from "../join-prompt/join-view";
import {
  AgentToolPickerCard,
  SingleAgentHero,
  isNewSingleAgent,
  type ConnectToolChoice,
} from "./my-agents-focus";
import {
  OutcomeLine as WriteLine,
  type WriteOutcome,
} from "@lorebay/ui/outcome-line";
import { useTranslations } from "#translator";

import { AgentDetail, statusTones } from "./agent-detail";
import { type AgentPaneFocusReturn } from "./agent-pane";
import { FailedTaskCard } from "./failed-recovery";
import { useBlockedTaskLabel } from "./agent-status-task";
import {
  agentToolFilterValue,
  connectionFor,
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

const MAX_ATTENTION_CARDS = 2;
const DISPLAY_DEFAULTS = {
  sort: "attention",
  facts: {
    space: false,
    tool: false,
    lastSeen: false,
    disconnected: false,
  },
} as const;
const ALLOWED_SORTS = ["attention", "name"] as const;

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
  viewerId?: string;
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
  decisionNotes?: Readonly<Record<string, WriteOutcome | undefined>>;
  decisionLocks?: ReadonlySet<string>;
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
    > & {
      onWatchJoin?: () => void;
    };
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
  sortExplicit?: boolean;
  onOrder: (order: AgentOrder) => void;
  receipt?: ReactNode;
  onBack: () => void;
  backHref?: string;
  onRefresh?: () => void;
  myAgentsBand?: ReactNode;
  myAgentsSetupLine?: ReactNode;
  agentRefusalEnd?: Readonly<Record<string, ReactNode>>;
  readRetryPrompt?: (agent: string, task: string) => Promise<string>;
  readFollowUpPrompt?: (agent: string, task: string) => Promise<string>;
  connectTools?: readonly ConnectToolChoice[];
  showToolGrid?: boolean;
  onChooseConnectTool?: (toolId: string) => void;
  onDoneConnect?: (agentId?: string) => void;
  initialNowMs?: number;
  setupCardLine?: ReactNode;
}

function rowFacts(
  record: AgentRecord,
  shown: Readonly<Record<string, boolean>>,
): { id: string; value: ReactNode }[] {
  const list: { id: string; value: ReactNode }[] = [];
  if (shown.space && record.spaces.length) {
    list.push({
      id: "space",
      value: record.spaces.map(({ name }) => name).join(", "),
    });
  }
  if (shown.tool && record.vendor) {
    list.push({ id: "tool", value: record.vendor });
  }
  if (shown.lastSeen && record.lastSeen) {
    list.push({ id: "lastSeen", value: record.lastSeen });
  }
  return list;
}

function RosterRow({
  record,
  navigation,
  phone,
  shownFacts,
  selected,
  requestOpen,
  openerId,
  onOpen,
  onDetails,
}: {
  record: AgentRecord;
  navigation: RouteNavigation;
  phone: boolean;
  shownFacts: Readonly<Record<string, boolean>>;
  selected?: boolean;
  requestOpen?: boolean;
  openerId?: string;
  onOpen?: () => void;
  onDetails?: (trigger: HTMLElement) => void;
}) {
  const t = useTranslations();
  const blocked = useBlockedTaskLabel(record.blockingTask, navigation);
  const readOnly = record.connection === "read-only";
  const line = phone
    ? undefined
    : readOnly
      ? record.line
        ? t("web.agents.myAgents.lastRead", { line: record.line })
        : t("web.agents.myAgents.nothingReadYet")
      : (record.task?.title ?? record.line);
  const statusLabel = record.statusLabel ?? record.status;
  const connectionNote =
    record.connectionLabel &&
    (record.connection !== "live" ||
      record.connectionLabel !== t("web.agents.myAgents.connectionConnected"))
      ? record.connectionLabel
      : undefined;
  const statusNode =
    !phone && blocked ? (
      connectionNote ? (
        <span className={styles.statusWithConnection}>
          <AgentStatus label={blocked} tone={statusTones[record.status]} />
          <span className={styles.connectionNote}>{connectionNote}</span>
        </span>
      ) : (
        <AgentStatus label={blocked} tone={statusTones[record.status]} />
      )
    ) : undefined;
  return (
    <AgentRow
      variant="roster"
      quiet
      agent={record}
      vendor={record.vendor}
      status={{
        label: statusLabel,
        tone: statusTones[record.status],
      }}
      statusNote={connectionNote}
      linkedStatus={statusNode}
      line={line}
      facts={phone ? undefined : rowFacts(record, shownFacts)}
      phone={phone}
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
          className={styles.createSpace}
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
  if (lined) {
    return (
      <section
        className={styles.setup}
        aria-label={t("web.agents.myAgents.setUpAgent")}
        tabIndex={-1}
      >
        {setupLine}
      </section>
    );
  }
  const connect = !viewerOnly && empty?.connect;
  if (hasSpaces && !connect) {
    return (
      <EmptyState
        reason="seal"
        sealPose="empty"
        title={t("web.agents.myAgents.noAgentsYet")}
        description={
          viewerOnly
            ? t("web.agents.myAgents.viewerOnlyLine", {
                namespace: `\u2068${namespace}\u2069`,
              })
            : t("web.agents.myAgents.emptyDescription")
        }
        action={
          !viewerOnly && join && !offline ? (
            <Button
              size={phone ? "touch" : "lg"}
              variant="primary"
              onClick={onJoin}
            >
              {t("web.agents.myAgents.addAgent")}
            </Button>
          ) : undefined
        }
      >
        {setupCardLine}
      </EmptyState>
    );
  }
  if (connect) {
    return (
      <section
        className={styles.setup}
        aria-label={t("web.agents.myAgents.setUpAgent")}
        tabIndex={-1}
      >
        {connect}
        {hasSpaces ? setupCardLine : createSpace}
      </section>
    );
  }
  return (
    <section
      className={styles.setup}
      aria-label={t("web.agents.myAgents.setUpAgent")}
      tabIndex={-1}
    >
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
    </section>
  );
}

function AgentRequest({
  request,
  record,
  navigation,
}: {
  request: Request;
  record: AgentRecord;
  navigation: RouteNavigation;
}) {
  const t = useTranslations();
  const shown = shownTarget(request.target);
  const space = record.spaces.find(({ id }) => id === request.target.spaceId);
  return (
    <div className={styles.request}>
      <p className={styles.requestByline}>
        <AgentFace agent={record} size="quiet" />
        <span>
          {t.rich("web.agents.myAgents.agentAsksAge", {
            name: record.name,
            age: request.age,
            v: (chunks) => <strong dir="auto">{chunks}</strong>,
          })}
        </span>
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
  note,
  locked,
  offline,
  canAnswer,
  onDecision,
  navigation,
}: {
  record: AgentRecord;
  phone: boolean;
  held?: AgentDecision;
  note?: WriteOutcome;
  locked?: boolean;
  offline: boolean;
  canAnswer?: boolean;
  onDecision?: MyAgentsViewProps["onDecision"];
  navigation: RouteNavigation;
}) {
  const t = useTranslations();
  const region = useRef<HTMLDivElement>(null);
  const request = record.request;
  const onUndo =
    request?.kind === "Question" && canAnswer && !offline && !locked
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
      <WriteLine
        outcome={outcome && note?.kind === "accepted" ? undefined : note}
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
          disabled={locked}
          holdKeyboardPicks
          askerTint={record.decisionTint}
          onDecision={(...details) => {
            if (!locked && !offline && canAnswer)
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

function WaitingAttentionCard({
  record,
  phone,
  held,
  note,
  locked,
  offline,
  canAnswer,
  onDecision,
  onMore,
}: {
  record: AgentRecord;
  phone: boolean;
  held?: AgentDecision;
  note?: WriteOutcome;
  locked?: boolean;
  offline: boolean;
  canAnswer?: boolean;
  onDecision?: MyAgentsViewProps["onDecision"];
  onMore: () => void;
}) {
  const t = useTranslations();
  const cardRef = useRef<HTMLElement>(null);
  const headingId = useId();
  const request = record.request;
  const onUndo =
    request?.kind === "Question" && canAnswer && !offline && !locked
      ? held?.undo
      : undefined;
  const undo = Boolean(onUndo);
  const wasHeld = useRef(undo);
  useLayoutEffect(() => {
    if (undo !== wasHeld.current) {
      cardRef.current
        ?.querySelector<HTMLElement>(
          undo ? "[data-decision-receipt]" : "button",
        )
        ?.focus({ preventScroll: true });
      wasHeld.current = undo;
    }
  }, [undo]);
  if (!request) return null;
  const outcome = held?.outcome;
  const inline = inlineAgentRequest(request);
  const space = record.spaces.find(({ id }) => id === request.target.spaceId);
  const recommended =
    inline?.kind === "Question"
      ? inline.options?.find((option) => option.recommended)
      : undefined;
  const canSubmit = Boolean(canAnswer && onDecision && !offline && !locked);
  return (
    <section
      ref={cardRef}
      className={styles.attentionCard}
      data-phone={phone || undefined}
      aria-labelledby={headingId}
    >
      <div className={styles.attentionMain}>
        <div className={styles.attentionHeading}>
          <AgentFace agent={record} size="quiet" />
          <div>
            <b id={headingId}>
              {t.rich("web.agents.myAgents.agentAsks", {
                name: record.name,
                v: (chunks) => <bdi>{chunks}</bdi>,
              })}
            </b>
            {space && <span>{space.name}</span>}
          </div>
        </div>
        <WriteLine
          outcome={outcome && note?.kind === "accepted" ? undefined : note}
        />
        {outcome ? (
          <Receipt
            receipt={{
              text:
                outcome.message ??
                t("web.agents.myAgents.outcomeDot", {
                  verb: outcome.verb.replaceAll(" ", "_"),
                  fallback: outcome.verb,
                  answer: outcome.answer,
                }),
              onUndo,
            }}
          />
        ) : (
          <h2 className={styles.attentionQuestion} dir="auto">
            {request.question}
          </h2>
        )}
      </div>
      {!outcome && (
        <div className={styles.attentionActions}>
          {recommended ? (
            <>
              <Button
                variant="primary"
                size={phone ? "touch" : "md"}
                disabled={!canSubmit}
                onClick={() => {
                  if (!canSubmit) return;
                  void onDecision?.(
                    request.id,
                    "Answered",
                    recommended.label,
                    true,
                    { pickedOptionId: recommended.id },
                  );
                }}
              >
                {recommended.label}
              </Button>
              <Button
                variant="secondary"
                size={phone ? "touch" : "md"}
                onClick={onMore}
              >
                {t("web.agents.myAgents.moreAnswers")}
              </Button>
            </>
          ) : (
            <Button
              variant="primary"
              size={phone ? "touch" : "md"}
              onClick={onMore}
            >
              {request.kind === "Question"
                ? t("web.agents.myAgents.answer")
                : t("web.agents.myAgents.review")}
            </Button>
          )}
        </div>
      )}
    </section>
  );
}

function hasAgentOutcomes(widget: Omit<ReturnedAndFailedAgentProps, "size">) {
  if (widget.state != null && widget.state.kind !== "ready") return true;
  return widget.records.some(
    (record) => record.current > 0 || (record.previous ?? 0) > 0,
  );
}

export function MyAgentsView({
  frame,
  namespace,
  navigation: navigationInput,
  phone,
  viewerId,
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
  decisionNotes,
  decisionLocks,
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
  sortExplicit,
  onOrder,
  receipt,
  onBack,
  backHref,
  onRefresh,
  myAgentsBand,
  myAgentsSetupLine,
  agentRefusalEnd,
  readRetryPrompt,
  readFollowUpPrompt,
  connectTools,
  showToolGrid,
  onChooseConnectTool,
  onDoneConnect,
  initialNowMs,
  setupCardLine,
}: MyAgentsViewProps) {
  const t = useTranslations();
  const webBase = useContext(FrameWebBase);
  const format = useFormats();
  const rosterId = useId();
  const {
    list: orderList,
    intent: orderIntent,
    select: selectOrder,
  } = useNamedOrderMotion(order);
  const [displayChoice, updateDisplay, resetDisplay] = useDisplayChoice({
    listKind: "my-agents",
    person: viewerId,
    defaults: DISPLAY_DEFAULTS,
    allowedSorts: ALLOWED_SORTS,
  });
  const [searchOpen, setSearchOpen] = useState(false);
  const [displayOpen, setDisplayOpen] = useState(false);
  const [attentionExpanded, setAttentionExpanded] = useState(false);
  const [failedSheetOpen, setFailedSheetOpen] = useState(false);
  const [controlsShown, setControlsShown] = useState(false);
  const [detailFocus, setDetailFocus] = useState<AgentPaneFocusReturn>();
  const [fallbackNowMs] = useState(() => Date.now());
  const [toaster] = useState(() => createToaster({ duration: 5000 }));
  const searchInput = useRef<HTMLInputElement>(null);
  const moreRef = useRef<HTMLButtonElement>(null);
  const addAgentTrigger = useRef<HTMLButtonElement>(null);
  const restoreJoinFocus = useRef<
    (() => HTMLElement | null | undefined) | undefined
  >(undefined);

  useEffect(() => {
    if (!receipt) return;
    const id = toaster(receipt);
    return () => {
      toaster.dismiss(id);
    };
  }, [receipt, toaster]);
  useEffect(() => {
    if (phone && searchOpen) searchInput.current?.focus();
  }, [phone, searchOpen]);
  useLayoutEffect(() => {
    const restore = restoreJoinFocus.current;
    if (selection || !restore) return;
    restoreJoinFocus.current = undefined;
    const frameId = requestAnimationFrame(() =>
      restore()?.focus({ preventScroll: true }),
    );
    return () => {
      cancelAnimationFrame(frameId);
    };
  }, [selection]);

  const showGroups = sponsoredCount >= 6;
  useEffect(() => {
    if (
      showGroups &&
      sortExplicit === false &&
      displayChoice.sort &&
      (displayChoice.sort === "attention" || displayChoice.sort === "name") &&
      displayChoice.sort !== order
    ) {
      onOrder(displayChoice.sort);
    }
  }, [displayChoice.sort, onOrder, order, showGroups, sortExplicit]);

  if (state === "not-found" || state === "no-access")
    return (
      <AddressStateView
        state={state === "not-found" ? "unknown" : state}
        onBack={onBack}
        phone={phone}
      />
    );
  if (state === "offline")
    return (
      <AddressStateView
        state="offline"
        onRetry={onRefresh ?? onBack}
        phone={phone}
      />
    );
  if (state === "loading")
    return (
      <section
        className={styles.workspace}
        data-phone={phone || undefined}
        aria-busy="true"
        aria-label={t("web.agents.myAgents.loading")}
      >
        <header
          className={styles.header}
          data-phone-header={phone ? "" : undefined}
        >
          <h1>{t("web.agents.myAgents.title")}</h1>
        </header>
        <Delayed className={styles.loading}>
          <Card className={styles.loadingRows}>
            {[54, 72, 61, 46, 67].map((width) => (
              <div className={styles.loadingRow} key={width}>
                <Skeleton className={styles.loadingTile} />
                <div className={styles.loadingWords}>
                  <Skeleton style={{ inlineSize: `${String(width)}%` }} />
                </div>
                <Skeleton />
              </div>
            ))}
          </Card>
        </Delayed>
      </section>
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
    isReleased("returned_failed", frame.released) &&
    returnedAndFailed &&
    hasAgentOutcomes(returnedAndFailed)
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
  const narrowed =
    search.trim() !== "" ||
    Object.values(filters).some((values) => values.length);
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
  const waitingItems = records.filter(
    ({ status, request }) => status === "Waiting on you" && request,
  );
  const failedItems = records.filter((record) => Boolean(record.failedTask));
  const attentionItems = [
    ...waitingItems.map((record) => ({ kind: "waiting" as const, record })),
    ...failedItems.map((record) => ({ kind: "failed" as const, record })),
  ];
  const desktopAttentionShown = attentionExpanded
    ? attentionItems
    : attentionItems.slice(0, MAX_ATTENTION_CARDS);
  const hiddenAttention = attentionItems.slice(MAX_ATTENTION_CARDS);
  const hiddenAllWaiting = hiddenAttention.every(
    (item) => item.kind === "waiting",
  );
  const hasAttentionCard = waitingItems.length > 0 || failedItems.length > 0;
  const total = page?.total ?? records.length;
  const noAgents =
    total === 0 &&
    (!page || (recent.length === 0 && page.continuation.kind === "end"));
  const showDisconnected =
    recent.length > 0 &&
    (Boolean(historyOpen) ||
      Boolean(displayChoice.facts.disconnected) ||
      total === 0);
  const isSingleAgent =
    !noAgents &&
    !showRosterControls &&
    !narrowed &&
    visible.length === 1 &&
    !showDisconnected;
  const singleRecord = isSingleAgent ? visible[0] : undefined;
  const singleIsNew = singleRecord ? isNewSingleAgent(singleRecord) : false;
  const useToolGrid =
    noAgents &&
    !empty?.openSpaces &&
    !filled(myAgentsSetupLine) &&
    Boolean(connectTools?.length) &&
    Boolean(showToolGrid);
  const size = phone ? "touch" : "lg";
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

  const displayProps: DisplayMenuProps = {
    presentation: phone ? "sheet" : "popover",
    open: displayOpen,
    onOpenChange: setDisplayOpen,
    finalFocus: phone ? () => moreRef.current : undefined,
    triggerLabel: t("web.agents.myAgents.display"),
    sorts: showRosterControls
      ? {
          value: order,
          options: [
            {
              id: "attention",
              label: t("web.agents.myAgents.sortAttention"),
            },
            { id: "name", label: t("web.agents.myAgents.sortName") },
          ],
          onChange: (value) => {
            if (value === "attention" || value === "name") {
              updateDisplay({ sort: value });
              selectOrder(value);
              onOrder(value);
            }
          },
        }
      : undefined,
    facts: [
      ...(!phone && !singleRecord
        ? [
            {
              id: "space",
              label: t("web.agents.myAgents.factSpace"),
              shown: Boolean(displayChoice.facts.space),
            },
            {
              id: "tool",
              label: t("web.agents.myAgents.factTool"),
              shown: Boolean(displayChoice.facts.tool),
            },
            {
              id: "lastSeen",
              label: t("web.agents.myAgents.factLastSeen"),
              shown: Boolean(displayChoice.facts.lastSeen),
            },
          ]
        : []),
      ...(recent.length > 0
        ? [
            {
              id: "disconnected",
              label: t("web.agents.myAgents.factDisconnected"),
              shown: Boolean(displayChoice.facts.disconnected),
            },
          ]
        : []),
    ],
    onFactChange: (id, shown) => {
      updateDisplay({ facts: { [id]: shown } });
    },
    changed:
      (showRosterControls && order !== "attention") ||
      Boolean(
        displayChoice.facts.space ||
        displayChoice.facts.tool ||
        displayChoice.facts.lastSeen ||
        displayChoice.facts.disconnected,
      ),
    onReset: () => {
      resetDisplay();
      if (showRosterControls && order !== "attention") {
        selectOrder("attention");
        onOrder("attention");
      }
    },
  };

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
        note={decisionNotes?.[record.request?.id ?? ""]}
        locked={decisionLocks?.has(record.request?.id ?? "")}
        onDecision={onDecision}
        navigation={navigation}
        offline={offline}
      />
    );
  }

  function renderRows(items: readonly AgentRecord[]) {
    return items.map((record) => {
      const openerId = `${rosterId}-${record.id}`;
      const openDetails = (trigger?: HTMLElement) => {
        if (!canOpenAgent) return;
        setDetailFocus(trigger ? { trigger, fallbackId: openerId } : undefined);
        onSelection({ kind: "agent", id: record.id });
      };
      return (
        <li key={`agent:${record.id}`} data-roster-row="">
          <RosterRow
            record={record}
            navigation={navigation}
            phone={phone}
            shownFacts={displayChoice.facts}
            selected={shown?.id === record.id}
            openerId={openerId}
            onOpen={
              canOpenAgent
                ? () => {
                    openDetails();
                  }
                : undefined
            }
          />
          {record.refusal && (
            <div className={styles.refusalLine}>
              <p>{record.refusal}</p>
              {agentRefusalEnd?.[record.id]}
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
        </li>
      );
    });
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
        if (phone && target === searchInput.current) setSearchOpen(true);
      }}
      className={styles.search}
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

  if (joinFlowProps) {
    return (
      <ConnectAgentPage
        {...joinFlowProps}
        onDone={(agentId) => {
          if (onDoneConnect) onDoneConnect(agentId);
          else close();
        }}
      />
    );
  }

  const hasDisplayChoices = Boolean(
    displayProps.sorts || displayProps.facts?.length,
  );
  const showPhoneDisplay = phone && !noAgents && hasDisplayChoices;
  const showPhoneAdd = phone && Boolean(join);
  const showDisconnectAll = Boolean(onDisconnectAll && total > 0);
  const hasOverflowMenu =
    showPhoneDisplay ||
    showPhoneAdd ||
    (showDisconnectAll && (!singleRecord || phone));
  const viewerOnly =
    Boolean(viewerNote) ||
    (spaces.length > 0 &&
      spaces.every((space) =>
        space.roleCode
          ? space.roleCode === "viewer"
          : space.role.toLowerCase() === "viewer",
      ));
  const homeHref =
    backHref ??
    allowedRouteHref(
      webBase,
      navigation,
      basedRouteHref(webBase, "start"),
      "start",
    );

  return (
    <section
      className={styles.workspace}
      data-empty={noAgents || undefined}
      data-focus={useToolGrid ? "picker" : singleRecord ? "single" : undefined}
      data-phone={phone || undefined}
      data-phone-bleed={phone && useToolGrid ? "" : undefined}
      aria-label={t("web.agents.myAgents.title")}
    >
      <header
        className={styles.header}
        data-phone-header={phone ? "" : undefined}
      >
        {phone && (
          <IconButton
            icon={ArrowLeft}
            size="touch"
            label={t("web.agents.myAgents.backToHome")}
            render={homeHref ? <a href={homeHref} /> : undefined}
            onClick={(event) => {
              if (homeHref) followRouteLink(event, homeHref, frame.onNavigate);
              else onBack();
            }}
          />
        )}
        <h1 tabIndex={-1}>{t("web.agents.myAgents.title")}</h1>
        <div className={styles.headerActions}>
          {!phone && !noAgents && hasDisplayChoices && (
            <DisplayMenu {...displayProps} />
          )}
          {!phone && !noAgents && join && (
            <Button
              ref={addAgentTrigger}
              variant={
                hasAttentionCard || singleIsNew ? "secondary" : "primary"
              }
              size="md"
              disabled={offline}
              onClick={() => {
                openJoin(() => addAgentTrigger.current);
              }}
            >
              {t("web.agents.myAgents.addAgent")}
            </Button>
          )}
          {showRosterControls && phone && (
            <IconButton
              data-section-search=""
              label={t("web.agents.myAgents.searchAgents")}
              icon={Search}
              size="touch"
              aria-expanded={showSearch}
              onClick={() => {
                if (showSearch) onSearch("");
                setSearchOpen(!showSearch);
              }}
            />
          )}
          {hasOverflowMenu && (
            <Menu presentation={phone ? "sheet" : "popover"}>
              <MenuTrigger
                render={
                  <IconButton
                    ref={moreRef}
                    icon={Ellipsis}
                    size={phone ? "touch" : "md"}
                    label={t("web.agents.myAgents.moreAgentActions")}
                  />
                }
              />
              <MenuContent align="end">
                {showPhoneDisplay && (
                  <MenuItem
                    onSelect={() => {
                      setDisplayOpen(true);
                    }}
                  >
                    {t("web.agents.myAgents.display")}
                  </MenuItem>
                )}
                {showPhoneAdd && (
                  <MenuItem
                    disabled={offline}
                    onSelect={() => {
                      openJoin(() => moreRef.current);
                    }}
                  >
                    {t("web.agents.myAgents.addAgent")}
                  </MenuItem>
                )}
                {showDisconnectAll && onDisconnectAll && (
                  <MenuItem disabled={offline} onSelect={onDisconnectAll}>
                    <span className={styles.menuLabel}>
                      {t.rich("web.agents.myAgents.disconnectAllIn", {
                        namespace,
                        v: (chunks) => <bdi>{chunks}</bdi>,
                      })}
                    </span>
                  </MenuItem>
                )}
              </MenuContent>
            </Menu>
          )}
        </div>
      </header>
      {phone && hasDisplayChoices && <DisplayMenu {...displayProps} />}
      {offline ? (
        <div className={styles.notice}>
          <OfflineNotice onRetry={onRefresh} />
        </div>
      ) : (
        <FrameOfflineNotice />
      )}
      <div className={styles.main}>
        {viewerNote && <p className={styles.note}>{viewerNote}</p>}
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
                {"\u00a0"}
                <span aria-hidden="true">›</span>
              </Link>
            </p>
          );
        })}
        {noAgents && !useToolGrid && frame.counts.waiting > 0 && inboxHref && (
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
        {unjoinedTools?.map(({ id, name, state: toolState }) => (
          <Notice key={id}>
            {t("web.agents.myAgents.connectedWithoutAgent", {
              tool: `\u2068${name}\u2069`,
              state: toolState,
            })}
          </Notice>
        ))}
        {noAgents ? (
          useToolGrid && !viewerOnly && connectTools ? (
            <AgentToolPickerCard
              namespace={namespace}
              tools={connectTools}
              phone={phone}
              offline={offline}
              onSelectTool={(toolId) => {
                if (offline) return;
                restoreJoinFocus.current = () => addAgentTrigger.current;
                if (onChooseConnectTool) onChooseConnectTool(toolId);
                else onSelection({ kind: "join" });
              }}
              createSpace={
                !offline && empty?.onCreateSpace && !empty.openSpaces ? (
                  <button
                    type="button"
                    className={styles.createSpacePlace}
                    onClick={empty.onCreateSpace}
                  >
                    {t("web.agents.myAgents.orCreateSpaceYourself")}
                  </button>
                ) : empty?.createSpaceHref && !offline ? (
                  <Link
                    variant="place"
                    className={styles.createSpacePlace}
                    href={
                      allowedRouteHref(
                        webBase,
                        navigation,
                        empty.createSpaceHref,
                        "namespace",
                      ) ?? empty.createSpaceHref
                    }
                    onClick={(event) => {
                      const href = allowedRouteHref(
                        webBase,
                        navigation,
                        empty.createSpaceHref,
                        "namespace",
                      );
                      if (href) followRouteLink(event, href, frame.onNavigate);
                    }}
                  >
                    {t("web.agents.myAgents.orCreateSpaceYourself")}
                  </Link>
                ) : undefined
              }
              setupLine={setupCardLine}
            />
          ) : (
            <AgentSetup
              namespace={namespace}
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
                }
              }
              join={join}
              offline={offline}
              hasSpaces={spaces.length > 0}
              viewerOnly={viewerOnly}
              onJoin={() => {
                openJoin(() => addAgentTrigger.current);
              }}
              onNavigate={frame.onNavigate}
              setupLine={myAgentsSetupLine}
              setupCardLine={setupCardLine}
            />
          )
        ) : (
          <>
            {!phone && desktopAttentionShown.length > 0 && (
              <div className={styles.attentionList}>
                {desktopAttentionShown.map((item) =>
                  item.kind === "waiting" && item.record.request ? (
                    <WaitingAttentionCard
                      key={`waiting:${item.record.request.id}`}
                      record={item.record}
                      phone={false}
                      held={decisions?.[item.record.request.id]}
                      offline={offline}
                      canAnswer={canAnswer?.(item.record.request.id)}
                      note={decisionNotes?.[item.record.request.id]}
                      locked={decisionLocks?.has(item.record.request.id)}
                      onDecision={onDecision}
                      onMore={() => {
                        if (item.record.request) {
                          onSelection({
                            kind: "request",
                            id: item.record.request.id,
                          });
                        }
                      }}
                    />
                  ) : item.record.failedTask ? (
                    <FailedTaskCard
                      key={`failed:${item.record.failedTask.id}`}
                      record={item.record}
                      task={item.record.failedTask}
                      navigation={navigation}
                      phone={false}
                      offline={offline}
                      readPrompt={
                        canOpenAgent && readRetryPrompt
                          ? (task) => readRetryPrompt(item.record.id, task)
                          : undefined
                      }
                      cardClassName={styles.attentionCard}
                      mainClassName={styles.attentionMain}
                      headingClassName={styles.attentionHeading}
                      reasonClassName={styles.failedReason}
                      actionsClassName={styles.attentionActions}
                    />
                  ) : null,
                )}
                {!attentionExpanded && hiddenAttention.length > 0 && (
                  <button
                    type="button"
                    className={styles.overflowRow}
                    onClick={() => {
                      setAttentionExpanded(true);
                    }}
                  >
                    <span>
                      {hiddenAllWaiting
                        ? t("web.agents.myAgents.moreWaitingOnYou", {
                            count: hiddenAttention.length,
                          })
                        : t("web.agents.myAgents.moreNeedLook", {
                            count: hiddenAttention.length,
                          })}
                    </span>
                    <Icon icon={ChevronRight} className={styles.overflowIcon} />
                  </button>
                )}
              </div>
            )}
            {phone && waitingItems.length > 0 && (
              <div className={styles.attentionList}>
                {(attentionExpanded
                  ? waitingItems
                  : waitingItems.slice(0, 1)
                ).map((item) =>
                  item.request ? (
                    <WaitingAttentionCard
                      key={`waiting:${item.request.id}`}
                      record={item}
                      phone
                      held={decisions?.[item.request.id]}
                      offline={offline}
                      canAnswer={canAnswer?.(item.request.id)}
                      note={decisionNotes?.[item.request.id]}
                      locked={decisionLocks?.has(item.request.id)}
                      onDecision={onDecision}
                      onMore={() => {
                        if (item.request) {
                          onSelection({
                            kind: "request",
                            id: item.request.id,
                          });
                        }
                      }}
                    />
                  ) : null,
                )}
                {!attentionExpanded && waitingItems.length > 1 && (
                  <button
                    type="button"
                    className={styles.overflowRow}
                    onClick={() => {
                      setAttentionExpanded(true);
                    }}
                  >
                    <span>
                      {t("web.agents.myAgents.moreWaitingOnYou", {
                        count: waitingItems.length - 1,
                      })}
                    </span>
                    <Icon icon={ChevronRight} className={styles.overflowIcon} />
                  </button>
                )}
              </div>
            )}
            {phone && failedItems.length > 0 && (
              <Card className={styles.failedSummaryCard}>
                <button
                  type="button"
                  className={styles.failedSummaryRow}
                  onClick={() => {
                    setFailedSheetOpen(true);
                  }}
                >
                  <span className={styles.failedSummaryLabel}>
                    <i data-dot="failed" aria-hidden="true" />
                    {t("web.agents.myAgents.tasksFailedSummary", {
                      count: failedItems.length,
                    })}
                  </span>
                  <Icon icon={ChevronRight} className={styles.overflowIcon} />
                </button>
              </Card>
            )}
            {showRosterControls && (
              <div className={styles.controls}>
                {phone ? (
                  <>
                    {showSearch && searchControl}
                    <FilterBar
                      {...filterProps}
                      variant="staged"
                      className={styles.phoneFilters}
                    />
                  </>
                ) : (
                  <>
                    {searchControl}
                    <FilterBar
                      {...filterProps}
                      variant="menu"
                      triggerLabel={t("web.agents.myAgents.filter")}
                    />
                  </>
                )}
              </div>
            )}
            {singleRecord ? (
              <SingleAgentHero
                record={singleRecord}
                phone={phone}
                offline={offline}
                webBase={webBase}
                navigation={navigation}
                canOpenAgent={canOpenAgent}
                nowMs={initialNowMs ?? fallbackNowMs}
                onOpenAgent={() => {
                  onSelection({ kind: "agent", id: singleRecord.id });
                }}
                onAddAgent={
                  join
                    ? () => {
                        openJoin(() => addAgentTrigger.current);
                      }
                    : undefined
                }
                showAddAgent={Boolean(join)}
                addAgentRef={addAgentTrigger}
                readFollowUpPrompt={readFollowUpPrompt}
                agentRefusalEnd={agentRefusalEnd?.[singleRecord.id]}
              />
            ) : (
              <NamedOrderMotion
                list={orderList}
                intent={orderIntent}
                order={rosterOrder}
                query={search}
                filters={filters}
                rowSelector="[data-roster-row]"
              >
                <div
                  ref={orderList}
                  className={phone ? styles.flatList : styles.rosterCard}
                >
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
                      {renderRows(visible)}
                    </ul>
                  )}
                </div>
              </NamedOrderMotion>
            )}
          </>
        )}
        {showDisconnected && (
          <section
            className={styles.history}
            aria-label={t("web.agents.myAgents.disconnectedLast30Days")}
          >
            <h2 className={styles.historyHeading}>
              {page
                ? t("web.agents.myAgents.disconnectedLast30Days")
                : t("web.agents.myAgents.disconnectedLast30DaysCount", {
                    count: recent.length,
                  })}
            </h2>
            <div className={phone ? styles.flatList : styles.rosterCard}>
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
                        quiet
                        agent={record}
                        line={record.historyLine}
                        phone={phone}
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
            </div>
          </section>
        )}
        {page && !noAgents && (
          <AgentRosterMore
            key={JSON.stringify([search, filters])}
            continuation={page.continuation}
            narrowed={narrowed}
            empty={visible.length === 0 && recent.length === 0}
            onNoMatch={() => searchInput.current?.focus()}
          />
        )}
      </div>
      {(filled(myAgentsBand) ||
        (!noAgents && (agentSpend || connectedTools || returnedWidget))) && (
        <div className={styles.widgetBand}>
          {myAgentsBand}
          {!noAgents && agentSpend && (
            <AgentSpend {...agentSpend} size={phone ? "phone" : "M"} />
          )}
          {!noAgents && connectedTools && (
            <ConnectedTools {...connectedTools} size={phone ? "phone" : "S"} />
          )}
          {!noAgents && returnedWidget && (
            <ReturnedAndFailed
              {...returnedWidget}
              size={phone ? "phone" : "M"}
            />
          )}
        </div>
      )}
      {answer?.request && (
        <ActionDialog
          title={answer.request.question}
          backLabel={t("web.agents.myAgents.title")}
          phone={phone}
          onClose={close}
          actions={
            phone ? (
              decisions?.[answer.request.id]?.outcome ? (
                <DialogDone />
              ) : (
                <DialogCancel phone variant="secondary" onClick={close} />
              )
            ) : undefined
          }
        >
          <AgentRequest
            request={answer.request}
            record={answer}
            navigation={navigation}
          />
          {decisionFor(answer)}
          {canOpenAgent && (
            <Button
              variant="ghost"
              size={size}
              onClick={() => {
                onSelection({ kind: "agent", id: answer.id });
              }}
            >
              {t("web.agents.myAgents.agentDetails")}
            </Button>
          )}
        </ActionDialog>
      )}
      {shown && (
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
      )}
      {phone && failedSheetOpen && (
        <PhoneSheet open={failedSheetOpen} onOpenChange={setFailedSheetOpen}>
          <PhoneSheetContent
            variant="question"
            title={t("web.agents.myAgents.failedTasksSheetTitle", {
              count: failedItems.length,
            })}
          >
            <div className={styles.failedSheetList}>
              {failedItems.map((record) =>
                record.failedTask ? (
                  <FailedTaskCard
                    key={record.failedTask.id}
                    record={record}
                    task={record.failedTask}
                    navigation={navigation}
                    phone
                    offline={offline}
                    readPrompt={
                      canOpenAgent && readRetryPrompt
                        ? (task) => readRetryPrompt(record.id, task)
                        : undefined
                    }
                    cardClassName={styles.failedSheetCard}
                    headingClassName={styles.attentionHeading}
                    reasonClassName={styles.failedReason}
                    actionsClassName={styles.attentionActions}
                  />
                ) : null,
              )}
            </div>
          </PhoneSheetContent>
        </PhoneSheet>
      )}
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
    </section>
  );
}
