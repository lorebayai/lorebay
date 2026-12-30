"use client";

import { useFormats } from "@lorebay/ui/format";
import { OverlayPresence } from "../../../shell/overlay-presence";
import { WidgetFrame } from "@lorebay/ui/widget-frame";
import {
  CardGrid,
  CardGridItem,
  LayoutList,
  templateChanges,
  type LayoutListEntry,
} from "@lorebay/ui/widget-grid";

import type { ComponentType } from "react";

import { PersonalLandingView } from "../personal-namespace/personal-landing-view";
import type { DecisionDetails, Request } from "../../spaces/requests/request";
import { RequestReview } from "../../spaces/requests/waiting-on-you/request-review";
import {
  AppFrame,
  FrameWebBase,
  type AppFrameProps,
} from "../../../shell/app-frame";
import {
  allowedRouteHref,
  basedRouteHref,
  followRouteLink,
  routeIsVisible,
  type RouteNavigation,
} from "../../../shell/route-navigation";
import { isReleased } from "../../../capabilities";
import { type RouteId } from "../../../routes";
import { filled } from "../../../slots";
import type { PersonalLandingState } from "../personal-namespace/personal-namespace-model";
import { AddressStateView } from "../../../shell/not-found/address-state-view";
import { PinUndoScope } from "../../../shell/pin-undo";
import { OfflineNotice, PageListState } from "../../../shell/state-view";
import { HomeAtWork as AgentList } from "@lorebay/ui/at-work-now";
import { Button } from "@lorebay/ui/button";
import { Card } from "@lorebay/ui/card";
import { Dock } from "@lorebay/ui/dock";
import {
  Drawer,
  DrawerBackdrop,
  DrawerContent,
  DrawerTitle,
} from "@lorebay/ui/drawer";
import { Icon } from "@lorebay/ui/icon";
import { IconButton } from "@lorebay/ui/icon-button";
import { HomeGoals as GoalList } from "@lorebay/ui/goals";
import { Link } from "@lorebay/ui/link";
import { Notice } from "@lorebay/ui/notice";
import { PageHeader } from "@lorebay/ui/page-header";
import { FrameOfflineNotice } from "../../../shell/frame-offline-notice";
import { Pagination } from "@lorebay/ui/pagination";
import { HomeSinceYouLooked } from "@lorebay/ui/since-you-looked";
import { Skeleton } from "@lorebay/ui/skeleton";
import { Tile } from "@lorebay/ui/tile";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { widgetTint } from "@lorebay/ui/widget-content";
import { WidgetGallerySuggestion } from "@lorebay/ui/widget-gallery";
import { ArrowUpRight, ChevronRight, LayoutGrid, X } from "lucide-react";
import {
  useCallback,
  useContext,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";
import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import {
  homeSentence,
  type HomeSentence,
  type SentenceClause,
} from "./sentence";

import {
  catalog,
  gallery,
  templates,
  widget,
  widgetKind,
  type WidgetKind,
  takesSpaces,
} from "./catalog";
import { EditablePins, type LayoutItem } from "./edit";
import css from "./home-page-view.module.css";
import { KnowledgeFocus, type HomeKnowledgeReview } from "./knowledge-focus";
import {
  agentEntry,
  homeWidgetLimit,
  linkedRequests,
  type HomeActionScope,
  type HomeState,
  requestHref,
  type HomeAgent,
  type HomeChange,
  type HomeContributor,
  type HomeEdit,
  type HomeGoal,
  type HomeGoalChange,
  homeSpaceHref,
  type HomeLayout,
  type HomeLayoutChange,
  type HomeMode,
  type HomePanel,
  type HomeQueue,
  type HomeSpace,
  type HomeWidgetStatus,
  type OpenRecord,
  type HomeFocus as View,
} from "./model";
import {
  SecondaryContent,
  secondaryHidden,
  type HomeSecondaryData,
} from "./secondary";
import {
  defaultPreferences,
  widgetOptions,
  type Preferences,
} from "./widget-options";
import {
  compareGoals,
  compareAgents,
  filterChanges,
  agentInSpace,
  matchesAgent,
  matchesGoal,
  orderRequests,
} from "./widget-order";
import {
  DecisionReceiptView,
  HomeAnswer,
  QuestionContext,
  QuestionSheet,
  RequestLine,
  WaitingContents,
  WidgetCard,
  WidgetOptions,
} from "./widgets";

type HomeFrame = Omit<AppFrameProps, "children" | "area">;

export type HomeSpaceWidget = {
  title: string;
  icon: import("lucide-react").LucideIcon;
  body: ReactNode;
  onOpen: () => void;
};

export interface HomePageViewProps {
  spaceWidgets?: Readonly<Partial<Record<string, HomeSpaceWidget>>>;
  frame?: HomeFrame;
  /** The host page already draws the app shell, so the view draws only Home. */
  embedded?: boolean;
  navigation: RouteNavigation;
  namespaceId: string;
  webBase?: string;
  namespaceName?: string;
  singleKeyShortcuts?: boolean;
  state?: HomeState;
  preferences?: Readonly<Record<string, Preferences>>;
  /** What the layout saved, until the person picks something else in a widget's menu. */
  savedPreferences?: Readonly<Record<string, Preferences>>;
  onPreferencesChange?: (id: string, preferences: Preferences) => void;
  phone?: boolean;
  mode?: HomeMode;
  canAnswer?: boolean;
  canEdit?: boolean;
  canStart?: boolean;
  canSeeStorage?: boolean;
  canBrowseSpaces?: boolean;
  spaceOwner?: { name: string; href: string };
  personal?: PersonalLandingState;
  firstName: string;
  firstVisit?: boolean;
  attention: "waiting" | "changes";
  layout: HomeLayout;
  edit?: HomeEdit;
  onStartEdit?: (panel: HomePanel) => void;
  /** A promise that rejects says the change was not saved. */
  onTemplateChange?: (id: string, scope: HomeActionScope) => unknown;
  onLayoutChange?: HomeLayoutChange;
  onOpenAddress?: (href: string) => void;
  onRefresh?: () => void;
  onRetryWidget?: (kind: WidgetKind) => void;
  widgetStates?: Partial<Record<WidgetKind, HomeWidgetStatus>>;
  leftSpace?: { itemId: string; name: string };
  /** Items limited only to spaces the person has left; each shrinks to one line. */
  leftItems?: ReadonlySet<string>;
  notices?: {
    setup?: boolean;
    template?: "decide";
    widget?: "knowledge";
  };
  onDismissNotice?: (notice: "setup" | "widget") => void;
  spaces: readonly HomeSpace[];
  queue: HomeQueue;
  focused?: View | null;
  initialFocus?: View;
  onFocusedChange?: (view: View | null) => void;
  focusedReview?: Request | null;
  initialReview?: Request;
  onFocusedReviewChange?: (request: Request | null) => void;
  knowledgeReviews?: Readonly<Record<string, HomeKnowledgeReview>>;
  resultReview?: "accepted" | "returned" | "declined" | "delivered";
  ResultReview?: ComponentType<{ request: Request; onClose: () => void }>;
  onReview?: (
    request: Request,
    verb: string,
    label: string,
    details: DecisionDetails | undefined,
    scope: HomeActionScope,
  ) => void | Promise<void>;
  goals: readonly HomeGoal[];
  currentGoals: readonly HomeGoal[];
  newestSpaceId?: string;
  agents: readonly HomeAgent[];
  contributors: Readonly<Record<string, HomeContributor>>;
  changes: readonly HomeChange[];
  changesByGoal?: readonly HomeGoalChange[];
  widgets: HomeSecondaryData;
  homeUpkeep?: ReactNode;
  hostWidget?: Readonly<Record<string, ReactNode>>;
  setupCardLine?: ReactNode;
  homeEmpty?: ReactNode;
  /** In place of the page's own next step: of Get started, once the person has a space. */
  emptyCard?: ReactNode;
  /** The Host's banner, such as a waiting invitation, above the page's content. */
  inboxBanner?: ReactNode;
  /** Whether a banner is currently open (distinct while a dismissed banner finishes collapsing). */
  hasBanner?: boolean;
  /** Kinds this server serves; the others are neither drawn nor offered. */
  offered?: (kind: WidgetKind) => boolean;
}
const fullListPageSize = 8;
const memberWidgetKinds: readonly WidgetKind[] = [
  "spend",
  "tools",
  "knowledge",
];
function usePaginationLabels() {
  const t = useTranslations();
  return {
    previous: t("web.home.pagination.previous"),
    previousPage: t("web.home.pagination.previousPage"),
    next: t("web.home.pagination.next"),
    nextPage: t("web.home.pagination.nextPage"),
    page: (number: string) => t("web.home.pagination.page", { number }),
    range: (range: ReactNode, total: ReactNode) => (
      <bdi>
        {t.rich("web.home.pagination.range", {
          r: () => range,
          t: () => total,
        })}
      </bdi>
    ),
  };
}

function PagedRows<T>({
  items,
  render,
}: {
  items: readonly T[];
  render: (page: readonly T[]) => ReactNode;
}) {
  const t = useTranslations();
  const paginationLabels = usePaginationLabels();
  const [requested, setPage] = useState(1);
  const page = Math.min(
    requested,
    Math.max(1, Math.ceil(items.length / fullListPageSize)),
  );
  const start = (page - 1) * fullListPageSize;
  return (
    <>
      {render(items.slice(start, start + fullListPageSize))}
      {items.length > fullListPageSize && (
        <Pagination
          aria-label={t("web.home.pagination.pages")}
          labels={paginationLabels}
          page={page}
          pageSize={fullListPageSize}
          total={items.length}
          onPageChange={setPage}
        />
      )}
    </>
  );
}

const connectSlot = "connect-ai";

/** Puts the card where Get started stands, below what waits on the person. */
function withConnectCard(
  items: readonly LayoutItem[],
  waits: boolean,
): readonly LayoutItem[] {
  const rest = items.filter(({ kind }) => kind !== "start");
  const at = waits && rest[0]?.kind === "waiting" ? 1 : 0;
  const card = widget("start", "M", connectSlot);
  return [...rest.slice(0, at), card, ...rest.slice(at)];
}

function frontWaiting(items: readonly LayoutItem[]) {
  if (items[0]?.kind === "waiting") return items;
  const first =
    items.find((item) => item.kind === "waiting") ?? widget("waiting", "L");
  return [first, ...items.filter((item) => item !== first)];
}

function copyLayout(layout: HomeLayout): HomeLayout {
  return {
    ...layout,
    pinIds: layout.pinIds && [...layout.pinIds],
    items: layout.items.map((item) => ({
      ...item,
      scope: item.scope && [...item.scope],
    })),
  };
}

function sameLayout(
  a: HomeLayout,
  b: HomeLayout,
  projectedPinIds: readonly string[],
) {
  const priorPins = a.pinIds ?? projectedPinIds;
  const newPins = b.pinIds ?? projectedPinIds;
  return (
    priorPins.length === newPins.length &&
    priorPins.every((id, index) => id === newPins[index]) &&
    a.id === b.id &&
    a.trackTemplate === b.trackTemplate &&
    a.items.length === b.items.length &&
    a.items.every((item, index) => {
      const other = b.items[index];
      const scope = item.scope ?? (item.space ? [item.space] : []);
      const otherScope = other?.scope ?? (other?.space ? [other.space] : []);
      return (
        other?.id === item.id &&
        other.kind === item.kind &&
        other.size === item.size &&
        other.subjectSpaceId === item.subjectSpaceId &&
        scope.length === otherScope.length &&
        scope.every((id, i) => id === otherScope[i])
      );
    })
  );
}

type LayoutAttempt = {
  id: number;
  base: HomeLayout;
  layout: HomeLayout;
  confirmed?: boolean;
};

function layoutAcknowledged(
  attempt: LayoutAttempt,
  projected: HomeLayout,
  projectedPinIds: readonly string[],
) {
  const projectionAtLeast =
    attempt.layout.revision !== undefined &&
    projected.revision !== undefined &&
    projected.revision >= attempt.layout.revision;
  if (attempt.confirmed && projectionAtLeast) return true;
  return (
    sameLayout(attempt.layout, projected, projectedPinIds) &&
    (attempt.confirmed ||
      !sameLayout(attempt.base, projected, projectedPinIds) ||
      (attempt.base.revision !== undefined &&
        projected.revision !== undefined &&
        projected.revision > attempt.base.revision))
  );
}

function pinsInOrder(
  pins: HomeSecondaryData["pinned"]["pins"],
  pinIds: readonly string[],
) {
  const known = new Map(pins.map((pin) => [pin.id, pin]));
  return pinIds.flatMap((id) => known.get(id) ?? []);
}

function arrangement(
  phone: boolean,
  items: readonly LayoutItem[],
  render: (item: LayoutItem) => ReactNode,
  afterWaiting?: ReactNode,
) {
  return (
    <CardGrid count={items.length} phone={phone}>
      {items.map((item, index) => (
        <CardGridItem key={item.id}>
          <div
            className={css.slot}
            data-layout-kind={item.kind}
            style={{ "--reading-order": index + 1 } as CSSProperties}
          >
            {render(item)}
            {afterWaiting && index === 0 && item.kind === "waiting"
              ? afterWaiting
              : null}
          </div>
        </CardGridItem>
      ))}
    </CardGrid>
  );
}

// Home, the no-space page and the personal page each draw their own title.
function focusTitle(page: HTMLElement | null) {
  const title = page?.querySelector("h1");
  if (!title) return;
  title.tabIndex = -1;
  title.focus({ preventScroll: true });
}

function EmptySpaceContact({
  owner,
  href,
  onNavigate,
}: {
  owner: NonNullable<HomePageViewProps["spaceOwner"]>;
  href?: string;
  onNavigate?: (href: string) => void;
}) {
  const t = useTranslations();
  return (
    <span dir="auto">
      {t.rich("web.home.emptySpace.askOwner", {
        name: owner.name,
        contact: (chunks) => {
          const name = <bdi>{chunks}</bdi>;
          return href ? (
            <Link
              variant="prose"
              className={css.ownerLink}
              href={href}
              onClick={(event) => {
                followRouteLink(event, href, onNavigate);
              }}
            >
              {name}
            </Link>
          ) : (
            name
          );
        },
      })}
    </span>
  );
}

function EditLayoutButton({
  onStartEdit,
}: {
  onStartEdit: NonNullable<HomePageViewProps["onStartEdit"]>;
}) {
  const t = useTranslations();
  return (
    <Button
      className={css.editLayout}
      variant="secondary"
      leadingIcon={LayoutGrid}
      data-home-edit-start=""
      onClick={() => {
        onStartEdit(null);
      }}
    >
      {t("web.home.view.editLayout")}
    </Button>
  );
}

function waitingKindCount(
  t: Translate,
  kind: Request["kind"],
  count: number,
): string {
  switch (kind) {
    case "Question":
      return t("web.home.view.waitingKindQuestion", { count });
    case "Approval":
      return t("web.home.view.waitingKindApproval", { count });
    case "Review":
      return t("web.home.view.waitingKindReview", { count });
    case "Goal decision":
      return t("web.home.view.waitingKindGoalDecision", { count });
  }
}

function renderGoalClause(
  t: Translate,
  clause: Extract<SentenceClause, { kind: "goal" }>,
) {
  const key =
    clause.status === "off"
      ? "web.home.sentence.goalOff"
      : clause.status === "risk"
        ? "web.home.sentence.goalRisk"
        : "web.home.sentence.goalOn";
  return t.rich(key, {
    name: clause.text,
    goal: (chunks) => <bdi>{chunks}</bdi>,
    status: (chunks) => <span className={css.sentenceStatus}>{chunks}</span>,
  });
}

function renderClauseBody(t: Translate, clause: SentenceClause): ReactNode {
  switch (clause.kind) {
    case "changes":
      return t("web.home.sentence.changes", { count: clause.count });
    case "waiting":
      return t("web.home.sentence.waiting", { count: clause.count });
    case "goals":
      return clause.status === "on"
        ? t("web.home.sentence.goalsOn")
        : clause.status === "off"
          ? t("web.home.sentence.goalsOff", { count: clause.count })
          : t("web.home.sentence.goalsRisk", { count: clause.count });
    case "goal":
      return renderGoalClause(t, clause);
  }
}

function renderHomeSentence(
  t: Translate,
  value: HomeSentence,
  onNavigate?: (href: string) => void,
) {
  const greeting =
    value.greeting.kind === "none" ? null : (
      <span className={css.sentenceGreeting}>
        {value.greeting.kind === "noSpace"
          ? t("web.home.sentence.noSpace")
          : value.greeting.kind === "waitingEmpty"
            ? t.rich("web.home.sentence.waitingEmpty", {
                name: value.greeting.name,
                person: (chunks) => <bdi>{chunks}</bdi>,
              })
            : t.rich("web.home.sentence.greeting", {
                name: value.greeting.name,
                person: (chunks) => <bdi>{chunks}</bdi>,
              })}
      </span>
    );
  const clauseContent = (clause: SentenceClause) => {
    const body = renderClauseBody(t, clause);
    const href = onNavigate ? clause.href : undefined;
    return href ? (
      <a
        href={href}
        title={
          clause.kind === "goal" && clause.goal.name !== clause.text
            ? clause.goal.name
            : undefined
        }
        onClick={(event) => {
          followRouteLink(event, href, onNavigate);
        }}
      >
        {body}
      </a>
    ) : (
      body
    );
  };
  const [first, second] = value.clauses;
  if (!first) return greeting;
  const clauses = second
    ? t.rich("web.home.sentence.two", {
        first: (chunks) => <span className={css.sentenceClause}>{chunks}</span>,
        firstBody: () => clauseContent(first),
        second: (chunks) => (
          <span className={css.sentenceClause}>{chunks}</span>
        ),
        secondBody: () => clauseContent(second),
      })
    : t.rich("web.home.sentence.one", {
        first: (chunks) => <span className={css.sentenceClause}>{chunks}</span>,
        firstBody: () => clauseContent(first),
      });
  if (!greeting) return clauses;
  return t.rich("web.home.sentence.withClauses", {
    g: () => greeting,
    c: () => clauses,
  });
}

/** Edit layout and its end unmount the control in use; focus follows to the next one. */
function useEditFocus(editing: boolean) {
  const was = useRef(editing);
  useEffect(() => {
    if (was.current === editing) return;
    was.current = editing;
    if (document.activeElement !== document.body) return;
    document
      .querySelector<HTMLElement>(
        editing
          ? '[data-home-edit-target="templates"]'
          : "[data-home-edit-start]",
      )
      ?.focus({ preventScroll: true });
  }, [editing]);
}

/** A save the server refuses for a reason the reader can act on; its message is shown. */
export class SaveRefused extends Error {}

export function HomePageView(props: HomePageViewProps) {
  const t = useTranslations();
  const inheritedBase = useContext(FrameWebBase);
  const base = props.webBase ?? inheritedBase;
  useEditFocus(Boolean(props.edit));
  const [error, setError] = useState<{
    namespaceId: string;
    message: string;
  }>();
  if (error && error.namespaceId !== props.namespaceId) setError(undefined);
  function setActionError(message: string | undefined) {
    setError(message ? { namespaceId: props.namespaceId, message } : undefined);
  }
  const onStartEdit = props.onStartEdit;
  const startEditing =
    onStartEdit &&
    ((panel: HomePanel) => {
      setActionError(undefined);
      onStartEdit(panel);
    });
  const {
    frame,
    navigation: suppliedNavigation,
    phone,
    mode = "ready",
  } = props;
  const navigation: RouteNavigation = {
    ...suppliedNavigation,
    restrictedTo:
      suppliedNavigation.restrictedTo === undefined
        ? frame?.restrictedTo
        : suppliedNavigation.restrictedTo,
    spaces: suppliedNavigation.spaces ?? frame?.spaces ?? props.spaces,
    onNavigate:
      props.onOpenAddress ?? suppliedNavigation.onNavigate ?? frame?.onNavigate,
  };
  if (!routeIsVisible(navigation, "home")) return null;
  const startEdit =
    mode === "ready" &&
    (props.state ?? "ready") === "ready" &&
    props.canEdit &&
    !props.edit &&
    startEditing;
  function content(compact: boolean) {
    return (
      <HomePageContent
        key={props.namespaceId}
        {...props}
        navigation={navigation}
        webBase={base}
        phone={phone || compact}
        onStartEdit={startEditing}
        actionError={error?.message}
        setActionError={setActionError}
      />
    );
  }
  return (
    <PinUndoScope>
      <FrameWebBase.Provider value={base}>
        {frame && !props.embedded ? (
          <div className={css.host}>
            <AppFrame
              {...frame}
              area="home"
              released={navigation.released}
              restrictedTo={navigation.restrictedTo}
              breadcrumb={undefined}
              title={
                mode === "unknown" || mode === "no-access" ? undefined : (
                  <div className={css.shellTitle}>
                    <span>{t("web.home.view.title")}</span>
                    {startEdit && <EditLayoutButton onStartEdit={startEdit} />}
                  </div>
                )
              }
              onNavigate={navigation.onNavigate ?? frame.onNavigate}
              phoneWorkspaceFooter={
                mode === "personal" ? undefined : frame.phoneWorkspaceFooter
              }
              scrollPhoneWorkspace
            >
              {({ compact }) => content(compact)}
            </AppFrame>
          </div>
        ) : (
          content(false)
        )}
      </FrameWebBase.Provider>
    </PinUndoScope>
  );
}

function HomePageContent({
  embedded,
  spaceWidgets,
  frame,
  navigation,
  namespaceId,
  namespaceName = frame?.namespace.name,
  singleKeyShortcuts = frame?.singleKeyShortcuts ?? false,
  webBase: base = "",
  state = "ready",
  preferences,
  savedPreferences,
  onPreferencesChange,
  phone = false,
  mode = "ready",
  canAnswer = false,
  canEdit = false,
  canStart = false,
  canSeeStorage = false,
  canBrowseSpaces = false,
  spaceOwner,
  personal,
  firstName,
  firstVisit = false,
  attention,
  layout: projectedLayout,
  edit,
  onStartEdit,
  onTemplateChange,
  onLayoutChange,
  onRefresh,
  onRetryWidget,
  widgetStates,
  leftSpace,
  leftItems,
  notices,
  onDismissNotice,
  spaces,
  queue: projectedQueue,
  focused,
  initialFocus,
  onFocusedChange,
  focusedReview,
  initialReview,
  onFocusedReviewChange,
  knowledgeReviews,
  resultReview,
  ResultReview,
  onReview,
  goals: projectedGoals,
  currentGoals: projectedCurrentGoals,
  newestSpaceId,
  agents: projectedRoster,
  contributors,
  changes: projectedChanges,
  changesByGoal = [],
  widgets: projectedWidgets,
  homeUpkeep,
  hostWidget,
  setupCardLine,
  homeEmpty,
  emptyCard,
  inboxBanner,
  hasBanner,
  offered,
  actionError,
  setActionError,
}: HomePageViewProps & {
  actionError: string | undefined;
  setActionError: (message: string | undefined) => void;
}) {
  const t = useTranslations();
  const format = useFormats();
  const widgetCatalog = catalog(t);
  const viewer = attention === "changes";
  const noSpace = mode === "no-space";
  const offline = mode === "offline";
  const loading = mode === "loading" || state === "loading";
  const failed = state === "failed";
  const unavailable = mode === "unknown" || mode === "no-access";
  const ready = state === "ready" && mode === "ready";
  const waitingReady =
    ready && (widgetStates?.waiting?.state ?? "ready") === "ready";
  const canDecide = canAnswer && waitingReady;
  const editing = canEdit && ready ? edit : undefined;
  const activeEdit = !!editing && !phone;
  const phoneEdit = !!editing && phone;
  const [lastReadyQueue, setLastReadyQueue] = useState(projectedQueue);
  if (waitingReady && lastReadyQueue !== projectedQueue)
    setLastReadyQueue(projectedQueue);
  const queue = waitingReady ? projectedQueue : lastReadyQueue;
  const allowedSpace = (id: string) =>
    spaces.some((space) => space.id === id) &&
    (navigation.spaces?.some((space) => space.id === id) ?? true);
  const goals = projectedGoals.filter(({ space }) => allowedSpace(space));
  const currentGoals = projectedCurrentGoals.filter(({ space }) =>
    allowedSpace(space),
  );
  const roster = projectedRoster.filter((agent) =>
    agentInSpace(agent, allowedSpace, true),
  );
  const seen = isReleased("seen_state", navigation.released);
  const recentChanges = seen
    ? projectedChanges.filter(({ space }) => allowedSpace(space))
    : [];
  const [localPrefs, setLocalPrefs] = useState<Record<string, Preferences>>({});
  const prefs = preferences ?? { ...savedPreferences, ...localPrefs };
  const optionData = {
    goals,
    widgets: projectedWidgets,
    agents: roster,
    queue,
    spaces,
  };
  function changePreferences(id: string, value: Preferences) {
    if (preferences === undefined)
      setLocalPrefs((current) => ({ ...current, [id]: value }));
    onPreferencesChange?.(id, value);
  }
  const [localRead, setLocalRead] = useState(initialFocus);
  const selectedRead =
    (focused === undefined ? localRead : focused) ?? undefined;
  function setRead(next: View | undefined) {
    if (focused === undefined) setLocalRead(next);
    onFocusedChange?.(next ?? null);
  }
  const [localReview, setLocalReview] = useState(initialReview);
  const selectedReview =
    focusedReview === undefined ? localReview : focusedReview;
  function setReview(next: Request | undefined) {
    if (focusedReview === undefined) setLocalReview(next);
    onFocusedReviewChange?.(next ?? null);
  }
  const [sheetRequest, setSheetRequest] = useState<Request>();
  const [layoutAttempts, setLayoutAttempts] = useState<
    readonly LayoutAttempt[]
  >([]);
  const [undoing, setUndoing] = useState<
    ReadonlyMap<string, "pending" | "done">
  >(() => new Map());
  const pinRecords = projectedWidgets.pinned.pins.filter(
    ({ kind }) => kind !== "file" && kind !== "link",
  );
  const projectedPinIds = pinRecords.map(({ id }) => id);
  const [canonicalLayout, setCanonicalLayout] = useState(projectedLayout);
  if (ready && canonicalLayout !== projectedLayout)
    setCanonicalLayout(projectedLayout);
  const shownLayout = ready ? projectedLayout : canonicalLayout;
  const layout = layoutAttempts.at(-1)?.layout ?? shownLayout;
  const pinIds = layout.pinIds ?? projectedPinIds;
  const widgets = {
    ...projectedWidgets,
    pinned: {
      ...projectedWidgets.pinned,
      pins: pinsInOrder(pinRecords, pinIds),
    },
  };
  if (ready) {
    const through = layoutAttempts.findLastIndex((attempt) =>
      layoutAcknowledged(attempt, projectedLayout, projectedPinIds),
    );
    if (through >= 0) setLayoutAttempts(layoutAttempts.slice(through + 1));
  }

  const accepted = useRef(new Map<string, () => Promise<void>>());
  const nextLayoutAttempt = useRef(0);
  const saveSession = useRef(0);
  const latestLayout = useRef(layout);
  const sameEventDraft = useRef<HomeLayout>(undefined);
  const pending = useRef(new Set<string>());
  const mounted = useRef(false);

  const flush = useCallback(function flushAccepted() {
    const actions = [...accepted.current.values()];
    accepted.current.clear();
    for (const action of actions) void action().finally(flushAccepted);
  }, []);

  useLayoutEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      flush();
    };
  }, [flush]);

  useLayoutEffect(() => {
    if (!ready || !waitingReady) flush();
  }, [ready, waitingReady, flush]);

  useLayoutEffect(() => {
    latestLayout.current = layout;
  }, [layout]);

  useLayoutEffect(() => {
    sameEventDraft.current = undefined;
  }, [editing?.layout]);

  function accept(
    key: string,
    run: () => unknown,
    settle?: (saved: boolean) => void,
    saveSessionId?: number,
  ) {
    if (pending.current.has(key)) return false;
    pending.current.add(key);
    accepted.current.set(key, async () => {
      let saved = false;
      try {
        saved = (await run()) !== false;
      } catch (error) {
        if (
          mounted.current &&
          (saveSessionId === undefined || saveSessionId === saveSession.current)
        )
          setActionError(
            error instanceof SaveRefused
              ? error.message
              : t("web.home.view.saveError"),
          );
      } finally {
        pending.current.delete(key);
        if (mounted.current) settle?.(saved);
      }
    });
    setActionError(undefined);
    queueMicrotask(flush);
    return true;
  }

  function actionScope(): HomeActionScope {
    return { namespaceId, namespace: navigation.namespace };
  }

  function changeTemplate(id: string) {
    const scope = actionScope();
    if (onTemplateChange)
      accept(`template:${id}`, () => onTemplateChange(id, scope));
  }

  function writeLayout(
    update: (layout: HomeLayout) => HomeLayout,
    callback = onLayoutChange,
    saveSessionId?: number,
  ) {
    if (!ready || !callback) return false;
    const scope = actionScope();
    const snapshot = copyLayout(update(latestLayout.current));
    const attemptId = ++nextLayoutAttempt.current;
    const action =
      saveSessionId === undefined
        ? `layout:${String(attemptId)}`
        : `save:${String(saveSessionId)}`;
    const base = {
      ...shownLayout,
      pinIds: shownLayout.pinIds ?? projectedPinIds,
    };
    if (
      !accept(
        action,
        async () => {
          const result = await callback(snapshot, scope);
          if (result && typeof result === "object" && mounted.current) {
            const current = copyLayout(result.current);
            setLayoutAttempts((attempts) =>
              attempts.map((attempt) =>
                attempt.id === attemptId
                  ? { ...attempt, layout: current, confirmed: true }
                  : attempt,
              ),
            );
          }
          return result;
        },
        (saved) => {
          if (!saved)
            setLayoutAttempts((attempts) =>
              attempts.filter(({ id }) => id !== attemptId),
            );
        },
        saveSessionId,
      )
    )
      return false;
    latestLayout.current = snapshot;
    setLayoutAttempts((attempts) => [
      ...attempts,
      { id: attemptId, base, layout: snapshot },
    ]);
    return true;
  }

  function acceptDraft(draft: HomeLayout) {
    sameEventDraft.current = draft;
    queueMicrotask(() => {
      if (sameEventDraft.current === draft) sameEventDraft.current = undefined;
    });
  }

  function changeDraft(items: LayoutItem[]) {
    if (!editing) return;
    if (editing.onItemsChange(items) === true)
      acceptDraft({ ...editDraft(editing.layout), items });
  }

  function editDraft(initial: HomeLayout) {
    const draft = sameEventDraft.current ?? initial;
    return { ...draft, pinIds: draft.pinIds ?? pinIds };
  }

  function changePinOrder(orderedIds: readonly string[]) {
    if (!editing?.onPinOrderChange) return;
    const draft = editDraft(editing.layout);
    const visible = new Set(orderedIds);
    const order = orderedIds[Symbol.iterator]();
    const next = draft.pinIds.map((id) =>
      visible.has(id) ? (order.next().value ?? id) : id,
    );
    if (editing.onPinOrderChange(next) === true)
      acceptDraft({ ...draft, pinIds: next });
  }

  function saveEdit() {
    if (!editing) return;
    const draft = editDraft(editing.layout);
    writeLayout(() => draft, editing.onSave, saveSession.current);
  }

  function cancelEdit() {
    if (!editing) return;
    saveSession.current += 1;
    setActionError(undefined);
    editing.onCancel();
  }

  function resetEdit() {
    if (editing) editing.onReset(editDraft(editing.layout));
  }

  const page = useRef<HTMLDivElement>(null);
  const retrying = useRef(false);
  useEffect(() => {
    if (!retrying.current) return;
    if (document.activeElement === document.body) focusTitle(page.current);
    if (!loading) retrying.current = false;
  }, [failed, loading, mode]);
  const receiptFocus = useRef<HTMLDivElement>(null);
  const restoreFocus = useRef<HTMLElement | null>(null);
  const [waitingAboveView, setWaitingAboveView] = useState(false);
  const open = queue.requests
    .filter(({ target }) => allowedSpace(target.spaceId))
    .sort(
      (a, b) =>
        Number(!!b.blocking) - Number(!!a.blocking) ||
        (a.due ?? Number.MAX_VALUE) - (b.due ?? Number.MAX_VALUE) ||
        b.minutes - a.minutes,
    );
  const stillWaiting = ({ id }: Request) => queue.pending?.has(id) ?? true;
  function currentRequest(selected: Request) {
    return open.find(
      ({ id, target }) =>
        id === selected.id &&
        target.spaceId === selected.target.spaceId &&
        target.section === selected.target.section &&
        target.objectKey === selected.target.objectKey,
    );
  }
  function currentQuestion(selected: Request) {
    const request = waitingReady ? currentRequest(selected) : undefined;
    if (
      request?.options &&
      (stillWaiting(request) || queue.receipts?.[request.id])
    )
      return request;
  }
  const selectedReviewRow =
    canDecide && selectedReview && currentRequest(selectedReview);
  const review =
    selectedReviewRow && stillWaiting(selectedReviewRow)
      ? selectedReviewRow
      : undefined;
  const widgetRequests = linkedRequests(open);
  const first = open[0];
  const firstId = first?.id;
  const [visitHadWaiting, setVisitHadWaiting] = useState(() => open.length > 0);
  const hadWaiting = visitHadWaiting || open.length > 0;
  if (hadWaiting && !visitHadWaiting) setVisitHadWaiting(true);
  const reading = <T,>(kind: WidgetKind, value: T) => {
    const availability = loading
      ? "loading"
      : offline || state === "stale"
        ? "stale"
        : failed
          ? "failed"
          : (widgetStates?.[kind]?.state ?? "ready");
    return availability === "ready"
      ? ({ state: availability, value } as const)
      : ({ state: availability } as const);
  };
  const waitingState = reading("waiting", null).state;
  // After a first visit it holds the front while it loads, so arriving requests move nothing.
  const waitingFirst =
    hadWaiting ||
    (!firstVisit &&
      waitingState === "loading" &&
      layout.items.some(({ kind }) => kind === "waiting"));
  function navigate(href: string) {
    if (navigation.onNavigate) navigation.onNavigate(href);
    else window.location.assign(href);
  }
  function permitted(
    href?: string,
    route?: RouteId | readonly RouteId[],
    spaceId?: string,
  ) {
    return allowedRouteHref(base, navigation, href, route, { spaceId });
  }
  function onOpenAddress(address?: string) {
    const href = permitted(address);
    if (href) navigate(href);
  }
  function homeRoute(
    route: "home" | "inbox" | "feed" | "my_agents",
    hash = "",
  ) {
    const override =
      frame?.accountLinks?.personal[route === "my_agents" ? "agents" : route];
    const authored = basedRouteHref(base, route);
    const href = override ?? authored;
    return allowedRouteHref(base, navigation, href && href + hash, route, {
      selectNamespace: true,
    });
  }
  const homeHref = homeRoute("home");
  const inboxHref = homeRoute("inbox");
  const feedHref = homeRoute("feed");
  const agentsHref = homeRoute("my_agents");
  const namespace = navigation.namespace;
  const namespaceHref = permitted(
    frame?.namespace.href ??
      (namespace
        ? basedRouteHref(base, "namespace", { namespace })
        : undefined),
    "namespace",
  );
  const spaceFor = (id?: string) => spaces.find((space) => space.id === id);
  function spaceRoute(
    id: string | undefined,
    route: RouteId,
    extras?: Record<string, string>,
    search = "",
  ) {
    const space = spaceFor(id);
    return (
      space && homeSpaceHref(base, navigation, space, route, extras, search)
    );
  }
  const activityHref = (id?: string) => spaceRoute(id, "space_feed");
  const spaceName = (id?: string) =>
    spaceFor(id)?.name ?? id ?? t("web.home.view.yourSpace");
  const visibleSpaceIds = spaces.map(({ id }) => id);
  const sentence = homeSentence(t, {
    name: firstName,
    loading,
    noSpace,
    firstVisit,
    attention:
      attention === "changes"
        ? {
            kind: "changes",
            count: reading(
              "changes",
              recentChanges.reduce(
                (total, space) =>
                  total + space.parts.reduce((sum, part) => sum + part, 0),
                0,
              ),
            ),
          }
        : {
            kind: "waiting",
            count:
              firstVisit &&
              !open.length &&
              reading("waiting", null).state === "ready"
                ? { state: "loading" }
                : reading("waiting", open.filter(stillWaiting).length),
          },
    goals: reading(
      "goals",
      goals.map((goal) => ({
        ...goal,
        href: spaceRoute(goal.space, "goal", { key: goal.key }),
      })),
    ),
    links: {
      waiting: inboxHref,
      changes: feedHref,
      goals: homeRoute("home", "#my-goals"),
    },
  });
  // The heading reserves the height it has once its own source has answered.
  const settled =
    reading(viewer ? "changes" : "waiting", null).state !== "loading";
  const [frozen, setFrozen] = useState(settled ? sentence : undefined);
  if (!frozen && settled) setFrozen(sentence);
  const initialSentence = frozen ?? sentence;
  function answer(
    request: Request,
    label: string,
    held: boolean,
    optionId?: string,
  ) {
    const callback = queue.onAnswer;
    if (
      !canDecide ||
      !callback ||
      currentQuestion(request) !== request ||
      !stillWaiting(request) ||
      (optionId !== undefined &&
        !request.options?.some(
          (option) => option.id === optionId && option.label === label,
        ))
    )
      return;
    const target = { ...request, target: { ...request.target } };
    const scope = actionScope();
    if (
      !accept(`answer:${request.id}`, () =>
        callback(target, label, held, optionId, scope),
      )
    )
      return;
    setSheetRequest(undefined);
    setRead(undefined);
    requestAnimationFrame(() => {
      const region = receiptFocus.current;
      const receipt =
        region?.querySelector<HTMLElement>(
          "[data-decision-receipt] + button",
        ) ??
        region?.querySelector<HTMLElement>(
          "[data-home-status] [data-decision-receipt]",
        ) ??
        region?.querySelector<HTMLElement>("[data-decision-receipt]") ??
        region?.querySelector<HTMLElement>("[data-home-question]");
      const dock = document.querySelector<HTMLElement>(
        "[data-decision-dock-button]",
      );
      (receipt ?? dock)?.focus({ preventScroll: true });
    });
  }

  const receiptText = queue.latestReceipt?.text;
  const receiptId = queue.latestReceipt?.id;
  useLayoutEffect(() => {
    if (!receiptText || document.activeElement !== document.body) return;
    receiptFocus.current
      ?.querySelector<HTMLElement>("[data-home-status] [data-decision-receipt]")
      ?.focus({ preventScroll: true });
  }, [receiptId, receiptText]);

  function rememberFocus() {
    restoreFocus.current =
      document.activeElement instanceof HTMLElement
        ? document.activeElement
        : null;
  }

  function closeReview() {
    setReview(undefined);
    requestAnimationFrame(() => {
      const target = restoreFocus.current;
      if (target?.isConnected) target.focus({ preventScroll: true });
      else
        receiptFocus.current
          ?.querySelector<HTMLElement>("[data-home-question]")
          ?.focus({ preventScroll: true });
    });
  }

  function decideReview(
    request: Request,
    verb: string,
    label: string,
    details?: DecisionDetails,
  ) {
    if (
      !canDecide ||
      !onReview ||
      currentRequest(request) !== request ||
      !stillWaiting(request)
    )
      return;
    const target = { ...request, target: { ...request.target } };
    const scope = actionScope();
    if (
      accept(`review:${request.id}`, () =>
        onReview(target, verb, label, details, scope),
      )
    )
      closeReview();
  }

  function openRequest(request: Request) {
    if (!canDecide || !allowedSpace(request.target.spaceId)) return;
    rememberFocus();
    if (request.options && queue.onAnswer) {
      if (phone) {
        setRead(undefined);
        setSheetRequest(request);
      } else {
        setRead({ request });
      }
    } else {
      if (queue.openReview) {
        queue.openReview(request);
        return;
      }
      if (request.changes && !knowledgeReviews?.[request.id]) {
        onOpenAddress(requestHref(request));
        return;
      }
      setSheetRequest(undefined);
      setRead(undefined);
      setReview(request);
    }
  }

  const onOpen: OpenRecord = (title, detail, href) => {
    const destination = permitted(href);
    const request =
      destination &&
      open.find(
        (item) =>
          permitted(requestHref(item), undefined, item.target.spaceId) ===
          destination,
      );
    if (request && canDecide) openRequest(request);
    else if (destination) navigate(destination);
    else if (!href) setRead({ title, detail });
  };

  function receiptFor(request?: Request) {
    const receipt = request ? queue.receipts?.[request.id] : undefined;
    if (!receipt || !request) return;
    return acceptedReceipt(receipt);
  }

  function acceptedReceipt(receipt: NonNullable<HomeQueue["latestReceipt"]>) {
    const { id, onUndo: callback } = receipt;
    const undo = id === undefined ? undefined : undoing.get(id);
    if (undo) return undo === "done" ? undefined : { text: receipt.text };
    if (id === undefined || !callback || !waitingReady)
      return { text: receipt.text };
    const scope = actionScope();
    return {
      text: receipt.text,
      onUndo: () => {
        if (
          !accept(
            `undo:${id}`,
            () => callback(scope),
            (saved) => {
              setUndoing((current) => {
                const next = new Map(current);
                if (saved) next.set(id, "done");
                else next.delete(id);
                return next;
              });
            },
          )
        )
          return;
        setUndoing((current) => new Map(current).set(id, "pending"));
        requestAnimationFrame(() => {
          receiptFocus.current
            ?.querySelector<HTMLElement>("[data-answer-option]")
            ?.focus({ preventScroll: true });
        });
      },
    };
  }
  const statusReceipt =
    queue.latestReceipt && acceptedReceipt(queue.latestReceipt);
  const baseItems = activeEdit
    ? editing.layout.items
    : waitingFirst && canAnswer
      ? layout.items.some(({ kind }) => kind === "waiting")
        ? frontWaiting(layout.items)
        : [
            { id: "waiting-forced", kind: "waiting", size: "M" as const },
            ...layout.items,
          ]
      : layout.items;
  const items =
    !activeEdit &&
    !waitingFirst &&
    widgetAllowed("done") &&
    !baseItems.some(({ kind }) => kind === "done") &&
    !secondaryHidden(widgets, undefined, layout.id === "follow", resultReview)
      ? [
          ...baseItems,
          { id: "done-fallback", kind: "done", size: "M" as const },
        ]
      : baseItems;
  const storageSpaces = canSeeStorage
    ? (navigation.spaces ?? []).filter(({ lead }) => lead)
    : [];
  function storageSubject(item: LayoutItem) {
    return (
      item.subjectSpaceId ??
      (item.scope?.length === 1 ? item.scope[0] : item.space)
    );
  }
  function widgetAllowed(kind: WidgetKind, item?: LayoutItem) {
    if (offered && !offered(kind)) return false;
    if (kind === "waiting") return canAnswer;
    if (kind === "start") return canStart;
    if (kind === "changes") return seen;
    if (kind === "feed") return routeIsVisible(navigation, "feed");
    if (kind === "agents") return routeIsVisible(navigation, "my_agents");
    if (kind === "goals") return isReleased("space_pages", navigation.released);
    if (kind === "live") return isReleased("live_view", navigation.released);
    if (kind === "spend" && !isReleased("figures", navigation.released))
      return false;
    if (kind === "cant-open")
      return item ? Boolean(spaceFor(item.subjectSpaceId)) : spaces.length > 0;
    if (kind === "pinned") return isReleased("pins", navigation.released);
    if (kind === "storage") {
      const subject = item ? storageSubject(item) : undefined;
      return subject
        ? storageSpaces.some(({ id }) => id === subject)
        : !item && storageSpaces.length > 0;
    }
    return !viewer || !memberWidgetKinds.includes(kind);
  }
  const widgetActionsUnavailable = (kind: WidgetKind) =>
    (!ready || reading(kind, null).state !== "ready") &&
    memberWidgetKinds.includes(kind);
  const renderItems = activeEdit
    ? items
    : items.filter(
        (item) =>
          (!widgetKind(item.kind) || widgetAllowed(item.kind, item)) &&
          !(
            item.kind === "done" &&
            !leftItems?.has(item.id) &&
            !loading &&
            widgetStates?.done?.state !== "failed" &&
            widgetStates?.done?.state !== "loading" &&
            secondaryHidden(
              widgets,
              item.scope ?? (item.space ? [item.space] : undefined),
              layout.id === "follow",
              resultReview,
            )
          ) &&
          !(
            item.kind === "waiting" &&
            !hadWaiting &&
            (waitingState === "ready" || waitingState === "loading")
          ),
      );
  const galleryOptions = gallery(t).filter(
    ({ kind }) => widgetKind(kind) && widgetAllowed(kind),
  );

  function updateItem(id: string, update: (item: LayoutItem) => LayoutItem) {
    const updated = (items: readonly LayoutItem[]) =>
      items.map((item) => (item.id === id ? update(item) : item));
    if (activeEdit) changeDraft(updated(editing.layout.items));
    else
      writeLayout((current) => ({ ...current, items: updated(current.items) }));
  }

  useEffect(() => {
    const card = receiptFocus.current;
    if (!phone || !firstId || !card) {
      setWaitingAboveView(false);
      return;
    }

    let scrollArea = card.parentElement;
    while (
      scrollArea &&
      !/^(auto|scroll)$/.test(getComputedStyle(scrollArea).overflowY)
    ) {
      scrollArea = scrollArea.parentElement;
    }
    const scrollTarget = scrollArea ?? window;
    const updateDock = () => {
      const top = Math.max(0, scrollArea?.getBoundingClientRect().top ?? 0);
      setWaitingAboveView(card.getBoundingClientRect().bottom <= top);
    };

    const resize = new ResizeObserver(updateDock);
    resize.observe(card);
    if (scrollArea) resize.observe(scrollArea);
    scrollTarget.addEventListener("scroll", updateDock, { passive: true });
    updateDock();
    return () => {
      scrollTarget.removeEventListener("scroll", updateDock);
      resize.disconnect();
    };
  }, [phone, firstId, layout, activeEdit]);
  function rowsFor(kind: WidgetKind, scope: readonly string[] = []) {
    const showScope = (code: string) => !scope.length || scope.includes(code);
    if (kind === "goals") return goals.filter((goal) => showScope(goal.space));
    return currentGoals.filter((goal) => showScope(goal.space));
  }

  function changeRows(
    subjectSpaceId: string | undefined,
    scopes: readonly string[],
    preference: Preferences,
    detail = false,
  ) {
    if (subjectSpaceId) {
      const rows = spaceFor(subjectSpaceId)
        ? changesByGoal.filter(({ space }) => space === subjectSpaceId)
        : [];
      return filterChanges(rows, preference, detail);
    }
    return filterChanges(
      recentChanges.filter(
        ({ space }) => !scopes.length || scopes.includes(space),
      ),
      preference,
      detail,
    );
  }

  function currentGoalSpace(
    subjectSpaceId: string | undefined,
    scopes: readonly string[],
  ) {
    if (!firstVisit) return undefined;
    const subject =
      subjectSpaceId ?? (scopes.length === 0 ? newestSpaceId : undefined);
    return spaceFor(subject)?.id;
  }

  const firstGoalWidget = renderItems.find(({ kind }) => kind === "goals")?.id;
  function renderWidget(item: LayoutItem, preview = false) {
    const spaceWidget = spaceWidgets?.[item.kind];
    if (spaceWidget)
      return (
        <WidgetFrame
          title={spaceWidget.title}
          icon={spaceWidget.icon}
          size={phone && !preview ? "phone" : item.size}
          headingLevel={2}
          onTitleOpen={preview ? undefined : spaceWidget.onOpen}
        >
          {spaceWidget.body}
        </WidgetFrame>
      );
    const { kind } = item;
    if (!widgetKind(kind)) {
      const fill = hostWidget?.[item.id];
      if (filled(fill)) return fill;
      return preview ? null : (
        <Card>
          <p className={css.widgetMessage}>{t("web.home.view.cantShow")}</p>
        </Card>
      );
    }
    if (!widgetAllowed(kind, item)) {
      if (preview) return null;
      return (
        <WidgetCard kind={kind} spaces={[]}>
          <p className={css.widgetMessage}>{t("web.home.view.cantView")}</p>
        </WidgetCard>
      );
    }
    const savedScopes = item.scope ?? (item.space ? [item.space] : []);
    const preference = prefs[item.id] ?? defaultPreferences;
    const subjectSpaceId =
      kind === "storage" ? storageSubject(item) : item.subjectSpaceId;
    const scopes = subjectSpaceId
      ? [subjectSpaceId]
      : preference.space === undefined
        ? savedScopes
        : preference.space
          ? [preference.space]
          : [];
    const scoped = (space: string) => !scopes.length || scopes.includes(space);
    const sortedGoals = rowsFor(kind, scopes)
      .filter((goal) => matchesGoal(goal, preference))
      .sort((a, b) => compareGoals(a, b, preference.order));
    const sortedRequests = orderRequests(
      open.filter((request) => scoped(request.target.spaceId)),
      preference,
      spaces,
      format.compare,
    );
    const waiting = kind === "waiting";
    const promoted = waiting && waitingFirst && items[0]?.id === item.id;
    const waitingRequests = promoted ? open : sortedRequests;
    const waitingLead = preview ? undefined : waitingRequests[0];
    const sortedAgents = roster
      .filter(
        (entry) =>
          agentInSpace(entry, scoped, !scopes.length) &&
          matchesAgent(entry, preference),
      )
      .sort((a, b) => compareAgents(a, b, preference.order));
    const current =
      kind === "changes" ? currentGoalSpace(subjectSpaceId, scopes) : undefined;
    const title = current
      ? t("web.home.view.currentGoalsIn", {
          space: `\u2068${spaceName(current)}\u2069`,
        })
      : widgetCatalog[kind].title;
    const actionsUnavailable = widgetActionsUnavailable(kind);
    const leftName = leftSpace?.itemId === item.id ? leftSpace.name : undefined;
    const left = leftName !== undefined || Boolean(leftItems?.has(item.id));
    const status = widgetStates?.[kind];
    // A preview shows its source's own state, so one still on its way doesn't read as empty.
    const availability = preview
      ? (status?.state ?? "ready")
      : reading(kind, null).state;
    const staleAge = !preview && status?.state === "stale" ? status.age : null;
    const body = left ? (
      <div className={css.widgetMessage}>
        <span>
          {leftName
            ? t.rich("web.home.view.leftSpace", {
                space: leftName,
                spaceMark: (chunks) => <bdi>{chunks}</bdi>,
              })
            : t("web.home.view.leftThisSpace")}
        </span>
        <Button
          variant="secondary"
          disabled={!ready || !onLayoutChange}
          onClick={() => {
            focusTitle(page.current);
            writeLayout((current) => ({
              ...current,
              items: current.items.filter(({ id }) => id !== item.id),
            }));
          }}
        >
          {t("web.home.view.remove")}
        </Button>
      </div>
    ) : availability === "failed" ? null : availability === "loading" ? (
      <div role="status" className={css.slow}>
        <span />
        <span />
        <span />
        <small>{t("web.home.view.stillLoading")}</small>
      </div>
    ) : kind === "waiting" ? (
      <WaitingContents
        requests={waitingRequests}
        actor={agentEntry(contributors, waitingLead?.askerId)}
        first={waitingLead}
        receipt={waitingLead && receiptFor(waitingLead)}
        statusReceipt={
          !preview && (promoted || !waitingFirst) ? statusReceipt : undefined
        }
        onAnswer={queue.onAnswer ? answer : undefined}
        navigation={navigation}
        shortcuts={singleKeyShortcuts}
        onOpenRequest={
          queue.openReview || onReview || ResultReview || knowledgeReviews
            ? openRequest
            : undefined
        }
        hideTotal={availability === "ready" && !offline && !preview}
        quiet={
          activeEdit ||
          !!read ||
          !!review ||
          offline ||
          availability !== "ready"
        }
        readOnly={
          !canAnswer ||
          activeEdit ||
          !!read ||
          !!review ||
          offline ||
          availability !== "ready"
        }
        phone={phone && !preview}
        preview={preview}
        inboxHref={inboxHref}
        onNavigate={navigation.onNavigate}
      />
    ) : kind === "goals" || current ? (
      <GoalList
        spaces={spaces}
        day={widgets.today}
        goals={
          current
            ? sortedGoals.filter((item) => item.space === current)
            : sortedGoals
        }
        onOpen={preview ? undefined : onOpen}
        limit={phone ? 3 : { S: 3, M: 5, L: 8 }[item.size]}
        detail={item.size === "L" && !current && !phone && !preview}
        history={item.size === "L" && !current && !phone && !preview}
        requests={widgetRequests}
        current={Boolean(current)}
        phone={phone && !preview}
      />
    ) : kind === "agents" ? (
      <AgentList
        spaces={spaces}
        agents={sortedAgents}
        requests={widgetRequests}
        phone={phone && !preview}
        onOpen={preview ? undefined : onOpen}
        onAsk={!canAnswer || offline ? undefined : openRequest}
        limit={phone ? 1 : { S: 3, M: 5, L: 8 }[item.size]}
        compact={item.size === "S"}
        detail={item.size === "L" && !phone && !preview}
        shownRequest={preview ? undefined : first?.id}
        onBring={
          canStart && !preview && agentsHref
            ? () => {
                navigate(agentsHref);
              }
            : undefined
        }
      />
    ) : kind === "changes" ? (
      <>
        {staleAge && (
          <p className={css.stale} dir="auto">
            {t.rich("web.home.view.lastUpdated", {
              age: staleAge,
              ageMark: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </p>
        )}
        <HomeSinceYouLooked
          spaces={spaces}
          activityHref={activityHref}
          changes={changeRows(subjectSpaceId, scopes, preference)}
          limit={phone || preview ? 3 : { S: 3, M: 5, L: 8 }[item.size]}
          phone={phone && !preview}
          onOpen={preview ? undefined : onOpen}
        />
      </>
    ) : (
      <SecondaryContent
        data={widgets}
        spaces={spaces}
        contributors={contributors}
        order={preference.order}
        filters={preference.filters}
        kind={kind}
        size={item.size}
        phone={phone && !preview}
        preview={preview}
        scope={scopes}
        visibleSpaces={visibleSpaceIds}
        waiting={open}
        goals={goals}
        followAlong={layout.id === "follow"}
        resultReview={resultReview}
        readOnly={viewer}
        offline={
          !ready ||
          availability !== "ready" ||
          (kind === "pinned" && activeEdit)
        }
        onOpen={onOpen}
        routeToSpace={spaceRoute}
        agentsHref={agentsHref}
        namespaceHref={namespaceHref}
        setupCardLine={setupCardLine}
        onHide={
          ready && onLayoutChange
            ? () => {
                writeLayout((current) => ({
                  ...current,
                  items: current.items.filter((entry) => entry.id !== item.id),
                }));
              }
            : undefined
        }
      />
    );

    function clearScope(scope: string) {
      if (preference.space !== undefined)
        changePreferences(item.id, { ...preference, space: "" });
      else if (onLayoutChange)
        updateItem(item.id, (entry) => {
          const current = entry.scope ?? (entry.space ? [entry.space] : []);
          const next = current.filter((id) => id !== scope);
          return { ...entry, space: next[0], scope: next };
        });
    }

    if (preview) return body;

    const headerHref =
      kind === "waiting"
        ? inboxHref
        : kind === "feed"
          ? scopes.length === 1
            ? (activityHref(scopes[0]) ?? feedHref)
            : feedHref
          : kind === "cant-open"
            ? spaceRoute(scopes[0], "files")
            : current
              ? spaceRoute(current, "goals", undefined, "?sort=health")
              : undefined;
    return (
      <div
        className={css.widgetSlot}
        id={item.id === firstGoalWidget ? "my-goals" : undefined}
        ref={waiting && (promoted || !waitingFirst) ? receiptFocus : undefined}
      >
        <WidgetCard
          kind={kind}
          spaces={spaces}
          title={title}
          waiting={kind === "waiting" && !!open.length}
          preview={preview}
          onOpen={
            left ||
            activeEdit ||
            kind === "start" ||
            actionsUnavailable ||
            availability === "loading" ||
            headerHref ||
            kind === "waiting" ||
            kind === "feed" ||
            kind === "cant-open" ||
            current
              ? undefined
              : () => {
                  setRead({
                    kind,
                    itemId: item.id,
                    scopes: savedScopes,
                    subjectSpaceId,
                  });
                }
          }
          href={left || activeEdit ? undefined : headerHref}
          onNavigate={navigation.onNavigate}
          prefs={preference}
          {...widgetOptions(t, kind, optionData, format.compare, {
            agentScope: scopes,
          })}
          showSpaceFilter={!left && !subjectSpaceId && takesSpaces(kind)}
          savedScopes={left ? [] : savedScopes}
          onPrefs={
            left ||
            activeEdit ||
            kind === "start" ||
            actionsUnavailable ||
            (kind === "waiting" && waitingFirst)
              ? undefined
              : (newPrefs) => {
                  changePreferences(item.id, newPrefs);
                }
          }
          scopes={
            left ||
            subjectSpaceId ||
            (kind === "waiting" && waitingFirst) ||
            activeEdit
              ? undefined
              : scopes
          }
          onRetry={
            !left && availability === "failed"
              ? () => onRetryWidget?.(kind)
              : undefined
          }
          loading={!left && availability === "loading"}
          onClear={
            actionsUnavailable ||
            !ready ||
            (preference.space === undefined && !onLayoutChange)
              ? undefined
              : clearScope
          }
        >
          {staleAge && !offline && kind !== "changes" && (
            <p className={css.stale} dir="auto">
              {t.rich("web.home.view.lastUpdated", {
                age: staleAge,
                ageMark: (chunks) => <bdi>{chunks}</bdi>,
              })}
            </p>
          )}
          {body}
        </WidgetCard>
      </div>
    );
  }

  function detailAccess(view: Extract<View, { kind: WidgetKind }>) {
    const item =
      layout.items.find(
        (item) => item.id === view.itemId && item.kind === view.kind,
      ) ??
      (view.subjectSpaceId
        ? { ...widget(view.kind, "L"), subjectSpaceId: view.subjectSpaceId }
        : undefined);
    const subject =
      view.kind === "storage" && item
        ? storageSubject(item)
        : view.subjectSpaceId;
    return {
      allowed:
        widgetAllowed(view.kind, item) &&
        (view.kind !== "storage" || Boolean(subject)),
      subject,
    };
  }

  function renderView(view: View) {
    if ("request" in view) {
      const receipt = receiptFor(view.request);
      return (
        <>
          <QuestionContext
            request={view.request}
            actor={agentEntry(contributors, view.request.askerId)}
            space={spaceFor(view.request.target.spaceId)}
            href={permitted(
              requestHref(view.request),
              undefined,
              view.request.target.spaceId,
            )}
            onNavigate={navigation.onNavigate}
          />
          <blockquote className={css.questionQuote}>
            {view.request.question}
          </blockquote>
          {view.trail ??
            (receipt ? (
              <DecisionReceiptView receipt={receipt} />
            ) : canDecide && stillWaiting(view.request) && queue.onAnswer ? (
              <HomeAnswer
                key={view.request.options
                  ?.flatMap(({ id, label }) => [id, label])
                  .map((value) => `${String(value.length)}:${value}`)
                  .join("")}
                request={view.request}
                actor={agentEntry(contributors, view.request.askerId)}
                phone={phone}
                navigation={navigation}
                shortcuts={singleKeyShortcuts}
                onAnswer={answer}
              />
            ) : null)}
        </>
      );
    }
    if ("title" in view) {
      const href = permitted(view.href);
      return (
        <>
          {!!view.detail && <p>{view.detail}</p>}
          {href && (
            <a
              className={css.recordLink}
              href={href}
              onClick={(event) => {
                followRouteLink(event, href, navigation.onNavigate);
              }}
            >
              {t.rich("web.home.view.openTitle", {
                title: view.title,
                titleMark: (chunks) => <bdi>{chunks}</bdi>,
              })}{" "}
              <ArrowUpRight size={16} />
            </a>
          )}
        </>
      );
    }
    const { allowed, subject } = detailAccess(view);
    if (!allowed) return <p>{t("web.home.view.cantView")}</p>;
    const preference = prefs[view.itemId ?? view.kind] ?? defaultPreferences;
    const scope =
      (view.kind === "storage" || view.kind === "cant-open") && subject
        ? [subject]
        : preference.space === undefined
          ? view.scopes
          : preference.space
            ? [preference.space]
            : undefined;
    const scoped = (space: string) => !scope?.length || scope.includes(space);
    switch (view.kind) {
      case "waiting": {
        const waiting = orderRequests(
          open.filter((item) => scoped(item.target.spaceId)),
          preference,
          spaces,
          format.compare,
        );
        const pending = waiting.filter(stillWaiting);
        return (
          <>
            {pending.length ? (
              <p className={css.listFacts}>
                {t("web.home.view.waitingFacts", {
                  waitingNumber: pending.length,
                  waiting: format.number(pending.length),
                  blockingNumber: pending.filter(({ blocking }) => blocking)
                    .length,
                  blocking: format.number(
                    pending.filter(({ blocking }) => blocking).length,
                  ),
                  oldest: pending.reduce((oldest, request) =>
                    request.minutes > oldest.minutes ? request : oldest,
                  ).age,
                })}
                <span>
                  {Array.from(new Set(pending.map(({ kind }) => kind)))
                    .map((kind) => {
                      const count = pending.filter(
                        (request) => request.kind === kind,
                      ).length;
                      return waitingKindCount(t, kind, count);
                    })
                    .join(" · ")}
                </span>
              </p>
            ) : (
              <p>{t("web.home.view.waitingEmpty")}</p>
            )}

            <PagedRows
              items={waiting}
              render={(page) => (
                <ul className={css.rows}>
                  {page.map((request) => (
                    <li key={request.id}>
                      <RequestLine
                        request={request}
                        actor={agentEntry(contributors, request.askerId)}
                        lead
                        receipt={receiptFor(request)}
                        onOpen={() => {
                          if (offline) onOpenAddress(requestHref(request));
                          else openRequest(request);
                        }}
                      />
                    </li>
                  ))}
                </ul>
              )}
            />
          </>
        );
      }
      case "goals":
        return (
          <PagedRows
            items={[
              ...goals.filter(
                (goal) => scoped(goal.space) && matchesGoal(goal, preference),
              ),
            ].sort((a, b) => compareGoals(a, b, preference.order))}
            render={(page) => (
              <GoalList
                spaces={spaces}
                day={widgets.today}
                goals={page}
                limit={8}
                onOpen={onOpen}
                detail
                history
                requests={widgetRequests}
                phone={phone}
              />
            )}
          />
        );
      case "agents":
        return (
          <>
            <PagedRows
              items={roster
                .filter(
                  (item) =>
                    agentInSpace(item, scoped, !scope?.length) &&
                    matchesAgent(item, preference),
                )
                .sort((a, b) => compareAgents(a, b, preference.order))}
              render={(page) => (
                <AgentList
                  spaces={spaces}
                  agents={page}
                  requests={widgetRequests}
                  limit={8}
                  detail
                  onOpen={onOpen}
                  onAsk={!canAnswer || offline ? undefined : openRequest}
                />
              )}
            />
          </>
        );
      case "changes": {
        const current = currentGoalSpace(view.subjectSpaceId, scope ?? []);
        if (current)
          return (
            <GoalList
              spaces={spaces}
              day={widgets.today}
              goals={currentGoals
                .filter((goal) => goal.space === current)
                .sort((a, b) => compareGoals(a, b, "default"))}
              onOpen={onOpen}
              phone={phone}
            />
          );
        const activity = activityHref(view.subjectSpaceId);
        return (
          <>
            <PagedRows
              items={changeRows(
                view.subjectSpaceId,
                scope ?? [],
                preference,
                true,
              )}
              render={(page) => (
                <HomeSinceYouLooked
                  spaces={spaces}
                  activityHref={activityHref}
                  changes={page}
                  limit={page.length}
                  phone={false}
                  showKinds
                  onOpen={onOpen}
                />
              )}
            />
            {(activity ?? feedHref) && (
              <a
                href={activity ?? feedHref}
                className={css.recordLink}
                onClick={(event) => {
                  const href = activity ?? feedHref;
                  if (href) followRouteLink(event, href, navigation.onNavigate);
                }}
              >
                {activity
                  ? t("web.home.view.spaceActivity")
                  : t("web.home.view.feed")}{" "}
                <ArrowUpRight size={16} />
              </a>
            )}
          </>
        );
      }
      default:
        return (
          <SecondaryContent
            data={widgets}
            spaces={spaces}
            contributors={contributors}
            kind={view.kind}
            size="L"
            phone={view.kind === "pinned" && phone}
            scope={scope}
            order={preference.order}
            filters={preference.filters}
            visibleSpaces={visibleSpaceIds}
            waiting={open}
            goals={goals}
            followAlong={layout.id === "follow"}
            resultReview={resultReview}
            readOnly={viewer}
            offline={offline}
            fullList
            onOpen={onOpen}
            routeToSpace={spaceRoute}
            agentsHref={agentsHref}
            namespaceHref={namespaceHref}
            setupCardLine={setupCardLine}
          />
        );
    }
  }

  function currentView(view: View | undefined): View | undefined {
    if (!view || unavailable || failed || loading || mode === "personal")
      return;
    if ("request" in view) {
      const request = currentQuestion(view.request);
      if (request) return request === view.request ? view : { request };
      return;
    }
    if ("title" in view)
      return !view.href || permitted(view.href) ? view : undefined;
    const { allowed, subject } = detailAccess(view);
    if (allowed && (subject === undefined || allowedSpace(subject)))
      return view;
  }
  const read = currentView(selectedRead);
  const readPreferences =
    read && "kind" in read
      ? (prefs[read.itemId ?? read.kind] ?? defaultPreferences)
      : defaultPreferences;
  const readGoalSpace =
    read && "kind" in read && read.kind === "changes"
      ? currentGoalSpace(read.subjectSpaceId, read.scopes ?? [])
      : undefined;
  const readTitle = read
    ? "request" in read
      ? read.request.question
      : "title" in read
        ? read.title
        : readGoalSpace
          ? t("web.home.view.currentGoalsIn", {
              space: `\u2068${spaceName(readGoalSpace)}\u2069`,
            })
          : widgetCatalog[read.kind].title
    : "";
  const activeQuestion =
    phone && canDecide && sheetRequest && currentQuestion(sheetRequest);

  const modal = Boolean(review || read || activeQuestion);
  const knowledgeReview = review && knowledgeReviews?.[review.id];
  const saveNotice = actionError && (
    <Notice tone="danger" role="alert">
      {actionError}
    </Notice>
  );

  return (
    <>
      <div
        ref={page}
        className={unavailable ? undefined : css.page}
        data-home=""
        data-phone={phone || undefined}
        data-edit={activeEdit || undefined}
        data-loading={loading || undefined}
      >
        {unavailable ? (
          <AddressStateView
            state={mode}
            phone={phone}
            backHref={homeHref}
            onNavigate={navigation.onNavigate}
            backLabel={t("web.home.view.backToHome")}
          />
        ) : mode === "personal" ? (
          <PersonalLandingView
            {...(personal ?? { state: "ready" })}
            phone={phone}
            navigation={navigation}
            webBase={base}
            homeEmpty={homeEmpty}
            emptyCard={emptyCard}
            inboxBanner={inboxBanner}
            hasBanner={hasBanner}
          />
        ) : failed ? (
          <>
            <PageHeader title={t("web.home.view.title")} />
            {inboxBanner}
            {saveNotice}
            <PageListState
              title={t("web.home.view.loadFailedTitle")}
              line={t("web.home.view.loadFailedLine")}
              pose="error"
              action={
                onRefresh && {
                  label: t("web.home.view.tryAgain"),
                  onClick: () => {
                    retrying.current = true;
                    onRefresh();
                  },
                }
              }
            />
          </>
        ) : (
          <>
            {noSpace ? (
              <PageHeader title={t("web.home.view.title")} />
            ) : (
              <header className={css.pageHead}>
                <h1
                  className={css.sentence}
                  data-home-heading
                  data-settling={settled ? undefined : ""}
                  dir="auto"
                >
                  <span className={css.sentenceMeasure} aria-hidden="true">
                    {renderHomeSentence(t, initialSentence)}
                  </span>
                  <span aria-live="polite">
                    {renderHomeSentence(t, sentence, navigation.onNavigate)}
                  </span>
                </h1>
                {(!frame || embedded || phone) &&
                  ready &&
                  canEdit &&
                  !activeEdit &&
                  onStartEdit && <EditLayoutButton onStartEdit={onStartEdit} />}
                {!phone &&
                  editing &&
                  (() => {
                    const draftItems = editing.layout.items;
                    const currentTitles = (kind: string) =>
                      spaceWidgets?.[kind]?.title ??
                      (widgetKind(kind) ? widgetCatalog[kind].title : kind);
                    const kindCounts = new Map<string, number>();
                    for (const item of draftItems)
                      kindCounts.set(
                        item.kind,
                        (kindCounts.get(item.kind) ?? 0) + 1,
                      );
                    const onEntries: LayoutListEntry[] = draftItems
                      .filter(
                        (item) =>
                          !widgetKind(item.kind) ||
                          widgetAllowed(item.kind, item),
                      )
                      .map((item) => {
                        const baseTitle = currentTitles(item.kind);
                        const scopeIds =
                          item.scope ?? (item.space ? [item.space] : []);
                        const duplicate = (kindCounts.get(item.kind) ?? 0) > 1;
                        const label =
                          duplicate && scopeIds.length === 1
                            ? `${baseTitle} (${spaceName(scopeIds[0])})`
                            : baseTitle;
                        const canScope =
                          widgetKind(item.kind) &&
                          !leftItems?.has(item.id) &&
                          !item.subjectSpaceId &&
                          takesSpaces(item.kind) &&
                          spaces.length > 0;
                        return {
                          id: item.id,
                          kind: item.kind,
                          label,
                          on: true,
                          lockedOn: item.kind === "waiting" && hadWaiting,
                          spaces: canScope
                            ? spaces.map(({ id, name }) => ({ id, name }))
                            : undefined,
                          selectedSpaceIds: scopeIds,
                          onScopeChange: canScope
                            ? (id, nextSpaces) => {
                                changeDraft(
                                  draftItems.map((other) =>
                                    other.id === id
                                      ? {
                                          ...other,
                                          scope: nextSpaces.length
                                            ? [...nextSpaces]
                                            : undefined,
                                          space: nextSpaces[0],
                                        }
                                      : other,
                                  ),
                                );
                              }
                            : undefined,
                        };
                      });
                    const onKinds = new Set(draftItems.map(({ kind }) => kind));
                    const offEntries: LayoutListEntry[] = galleryOptions
                      .filter(({ kind }) => !onKinds.has(kind))
                      .map(({ kind, title }) => ({
                        id: `off:${kind}`,
                        kind,
                        label: title,
                        on: false,
                      }));
                    const setItems = templates(t).map((entry) => {
                      const allowed = entry.items.filter(
                        ({ kind }) => !widgetKind(kind) || widgetAllowed(kind),
                      );
                      return {
                        id: entry.id,
                        name: entry.name,
                        description: entry.job,
                        active: entry.id === editing.layout.id,
                        changes: templateChanges(
                          draftItems.map((item) => ({
                            key: item.id,
                            id: item.kind,
                            size: item.size,
                            scope: item.scope,
                          })),
                          {
                            id: entry.id,
                            name: entry.name,
                            items: allowed.map((item) => ({
                              id: item.kind,
                              size: item.size,
                              scope: item.scope,
                            })),
                          },
                        ),
                      };
                    });
                    const atLimit =
                      (editing.itemCount ?? draftItems.length) >=
                      homeWidgetLimit;
                    return (
                      <LayoutList
                        open
                        phone={false}
                        disabled={offline}
                        mode="manual"
                        trigger={
                          <Button
                            className={css.editLayout}
                            variant="secondary"
                            leadingIcon={LayoutGrid}
                          >
                            {t("web.home.view.editLayout")}
                          </Button>
                        }
                        entries={[...onEntries, ...offEntries]}
                        error={
                          (editing.layoutChanged || actionError) && (
                            <Notice tone="danger" role="alert">
                              {editing.layoutChanged
                                ? t("web.home.edit.layoutChanged")
                                : actionError}
                            </Notice>
                          )
                        }
                        limitReached={
                          atLimit
                            ? t("web.home.edit.limitNotice", {
                                limit: homeWidgetLimit,
                              })
                            : undefined
                        }
                        onOpenChange={(next) => {
                          if (!next) cancelEdit();
                        }}
                        onToggle={(id, on) => {
                          if (on) {
                            const kind = id.replace(/^off:/u, "");
                            editing.onAdd(kind);
                          } else {
                            changeDraft(
                              draftItems.filter((item) => item.id !== id),
                            );
                          }
                        }}
                        onReorder={(onIds) => {
                          const byId = new Map(
                            draftItems.map((item) => [item.id, item]),
                          );
                          const next = onIds.flatMap((id) => {
                            const found = byId.get(id);
                            return found ? [found] : [];
                          });
                          const untouched = draftItems.filter(
                            (item) => !onIds.includes(item.id),
                          );
                          changeDraft([...next, ...untouched]);
                        }}
                        beforeSets={
                          <>
                            {editing.onPinOrderChange &&
                              isReleased("pins", navigation.released) && (
                                <EditablePins
                                  pins={pinsInOrder(
                                    pinRecords,
                                    editing.layout.pinIds ?? pinIds,
                                  )}
                                  onReorder={changePinOrder}
                                />
                              )}
                            {homeUpkeep}
                          </>
                        }
                        sets={setItems}
                        onApplySet={(id) => {
                          onTemplateChange?.(id, actionScope());
                        }}
                        onReset={resetEdit}
                        onCancel={cancelEdit}
                        onSave={saveEdit}
                      />
                    );
                  })()}
              </header>
            )}

            {!activeEdit && saveNotice}
            {offline ? (
              <OfflineNotice onRetry={onRefresh} />
            ) : (
              state !== "stale" && <FrameOfflineNotice />
            )}
            {state === "stale" && (
              <OfflineNotice onRetry={onRefresh}>
                {t("web.home.view.staleNotice")}
              </OfflineNotice>
            )}

            {inboxBanner}

            {notices?.template &&
              isReleased("template_suggestions", navigation.released) && (
                <div className={css.introNote}>
                  <span>{t("web.home.view.setupComplete")}</span>
                  {ready && canEdit && (
                    <Button
                      variant="ghost"
                      onClick={() => {
                        changeTemplate("decide");
                      }}
                    >
                      <span className={css.withArrow}>
                        {t("web.home.view.switchToDecide")}{" "}
                        <Icon icon={ChevronRight} />
                      </span>
                    </Button>
                  )}
                  <IconButton
                    className={css.touchIcon}
                    icon={X}
                    label={t("web.home.view.dismissSetup")}
                    onClick={() => onDismissNotice?.("setup")}
                  />
                </div>
              )}

            {notices?.widget &&
              ready &&
              canEdit &&
              onLayoutChange &&
              isReleased("suggestions", navigation.released) &&
              widgetAllowed("knowledge") &&
              layout.items.length < homeWidgetLimit && (
                <WidgetGallerySuggestion
                  variant="line"
                  phone={phone}
                  title={widgetCatalog.knowledge.title}
                  labels={{
                    question: (title) =>
                      t("web.home.view.addWidgetQuestion", { title }),
                  }}
                  onAdd={() => {
                    if (
                      writeLayout((current) => ({
                        ...current,
                        items: [
                          ...current.items,
                          widget("knowledge", "S", "suggested-knowledge"),
                        ],
                      }))
                    )
                      onDismissNotice?.("widget");
                  }}
                  onDismiss={() => onDismissNotice?.("widget")}
                />
              )}
            {noSpace ? (
              filled(emptyCard) ? (
                emptyCard
              ) : (
                <PageListState
                  title={t("web.home.sentence.noSpace")}
                  line={
                    canBrowseSpaces && namespaceHref && namespaceName ? (
                      t.rich("web.home.view.findOpenSpace", {
                        space: namespaceName,
                        spaceMark: (chunks) => <bdi>{chunks}</bdi>,
                      })
                    ) : spaceOwner ? (
                      <EmptySpaceContact
                        owner={spaceOwner}
                        href={permitted(spaceOwner.href)}
                        onNavigate={navigation.onNavigate}
                      />
                    ) : (
                      t("web.home.view.askAdmin")
                    )
                  }
                  actionContent={
                    canBrowseSpaces && namespaceHref && namespaceName ? (
                      <Button
                        // The banner holds the view's one primary action.
                        variant={
                          (hasBanner ?? Boolean(inboxBanner))
                            ? "secondary"
                            : "primary"
                        }
                        size="lg"
                        render={<a href={namespaceHref} />}
                        onClick={(event) => {
                          followRouteLink(
                            event,
                            namespaceHref,
                            navigation.onNavigate,
                          );
                        }}
                      >
                        {t.rich("web.home.view.browseSpaces", {
                          space: namespaceName,
                          spaceMark: (chunks) => <bdi>{chunks}</bdi>,
                        })}
                      </Button>
                    ) : undefined
                  }
                />
              )
            ) : loading ? (
              <div
                role="status"
                aria-busy="true"
                className={css.templateSkeleton}
              >
                <VisuallyHidden>{t("web.home.view.loading")}</VisuallyHidden>
                {arrangement(phone, renderItems, (item) => (
                  <div
                    className={css.skeletonCard}
                    data-size={item.size}
                    aria-hidden="true"
                  >
                    <Skeleton className={css.skeletonHeading} />
                    <Skeleton className={css.skeletonFigure} />
                    <Skeleton className={css.skeletonRow} />
                    {item.size !== "S" && (
                      <Skeleton className={css.skeletonRow} />
                    )}
                  </div>
                ))}
              </div>
            ) : (
              <>
                {roster.some((agent) => agent.state === "Failed") &&
                  (phone ||
                    !renderItems.some(({ kind }) => kind === "agents")) && (
                    <div className={css.failedAgents}>
                      <AgentList
                        agents={roster.filter(
                          (agent) => agent.state === "Failed",
                        )}
                        spaces={spaces}
                        requests={widgetRequests}
                        onOpen={onOpen}
                        onAsk={openRequest}
                        phone={phone}
                        shownRequest={first?.id}
                      />
                    </div>
                  )}
                {activeEdit
                  ? arrangement(
                      phone,
                      editing.layout.items.filter(
                        (item) =>
                          !widgetKind(item.kind) ||
                          widgetAllowed(item.kind, item),
                      ),
                      (item) => renderWidget(item),
                    )
                  : arrangement(
                      phone,
                      filled(emptyCard)
                        ? // Not while the queue only loads: the card would move once it answers empty.
                          withConnectCard(renderItems, hadWaiting)
                        : renderItems,
                      (item) =>
                        item.id === connectSlot
                          ? emptyCard
                          : renderWidget(item),
                      phone && open.length > 1 && inboxHref ? (
                        <p className={css.phoneMore}>
                          <Link
                            href={inboxHref}
                            onClick={(event) => {
                              followRouteLink(
                                event,
                                inboxHref,
                                navigation.onNavigate,
                              );
                            }}
                          >
                            {t("web.home.sentence.phoneMoreInInbox", {
                              count: open.length - 1,
                            })}
                          </Link>
                        </p>
                      ) : undefined,
                    )}
                {phone &&
                  editing &&
                  (() => {
                    const draftItems = editing.layout.items;
                    const currentTitles = (kind: string) =>
                      spaceWidgets?.[kind]?.title ??
                      (widgetKind(kind) ? widgetCatalog[kind].title : kind);
                    const kindCounts = new Map<string, number>();
                    for (const item of draftItems)
                      kindCounts.set(
                        item.kind,
                        (kindCounts.get(item.kind) ?? 0) + 1,
                      );
                    const onEntries: LayoutListEntry[] = draftItems
                      .filter(
                        (item) =>
                          !widgetKind(item.kind) ||
                          widgetAllowed(item.kind, item),
                      )
                      .map((item) => {
                        const baseTitle = currentTitles(item.kind);
                        const scopeIds =
                          item.scope ?? (item.space ? [item.space] : []);
                        const duplicate = (kindCounts.get(item.kind) ?? 0) > 1;
                        const label =
                          duplicate && scopeIds.length === 1
                            ? `${baseTitle} (${spaceName(scopeIds[0])})`
                            : baseTitle;
                        const canScope =
                          widgetKind(item.kind) &&
                          !leftItems?.has(item.id) &&
                          !item.subjectSpaceId &&
                          takesSpaces(item.kind) &&
                          spaces.length > 0;
                        return {
                          id: item.id,
                          kind: item.kind,
                          label,
                          on: true,
                          lockedOn: item.kind === "waiting" && hadWaiting,
                          spaces: canScope
                            ? spaces.map(({ id, name }) => ({ id, name }))
                            : undefined,
                          selectedSpaceIds: scopeIds,
                          onScopeChange: canScope
                            ? (id, nextSpaces) => {
                                changeDraft(
                                  draftItems.map((other) =>
                                    other.id === id
                                      ? {
                                          ...other,
                                          scope: nextSpaces.length
                                            ? [...nextSpaces]
                                            : undefined,
                                          space: nextSpaces[0],
                                        }
                                      : other,
                                  ),
                                );
                              }
                            : undefined,
                        };
                      });
                    const onKinds = new Set(draftItems.map(({ kind }) => kind));
                    const offEntries: LayoutListEntry[] = galleryOptions
                      .filter(({ kind }) => !onKinds.has(kind))
                      .map(({ kind, title }) => ({
                        id: `off:${kind}`,
                        kind,
                        label: title,
                        on: false,
                      }));
                    const setItems = templates(t).map((entry) => {
                      const allowed = entry.items.filter(
                        ({ kind }) => !widgetKind(kind) || widgetAllowed(kind),
                      );
                      return {
                        id: entry.id,
                        name: entry.name,
                        description: entry.job,
                        active: entry.id === editing.layout.id,
                        changes: templateChanges(
                          draftItems.map((item) => ({
                            key: item.id,
                            id: item.kind,
                            size: item.size,
                            scope: item.scope,
                          })),
                          {
                            id: entry.id,
                            name: entry.name,
                            items: allowed.map((item) => ({
                              id: item.kind,
                              size: item.size,
                              scope: item.scope,
                            })),
                          },
                        ),
                      };
                    });
                    const atLimit =
                      (editing.itemCount ?? draftItems.length) >=
                      homeWidgetLimit;
                    return (
                      <LayoutList
                        open
                        phone={phoneEdit}
                        disabled={offline}
                        mode="manual"
                        entries={[...onEntries, ...offEntries]}
                        error={
                          (editing.layoutChanged || actionError) && (
                            <Notice tone="danger" role="alert">
                              {editing.layoutChanged
                                ? t("web.home.edit.layoutChanged")
                                : actionError}
                            </Notice>
                          )
                        }
                        limitReached={
                          atLimit
                            ? t("web.home.edit.limitNotice", {
                                limit: homeWidgetLimit,
                              })
                            : undefined
                        }
                        onOpenChange={(next) => {
                          if (!next) cancelEdit();
                        }}
                        onToggle={(id, on) => {
                          if (on) {
                            const kind = id.replace(/^off:/u, "");
                            editing.onAdd(kind);
                          } else {
                            changeDraft(
                              draftItems.filter((item) => item.id !== id),
                            );
                          }
                        }}
                        onReorder={(onIds) => {
                          const byId = new Map(
                            draftItems.map((item) => [item.id, item]),
                          );
                          const next = onIds.flatMap((id) => {
                            const found = byId.get(id);
                            return found ? [found] : [];
                          });
                          const untouched = draftItems.filter(
                            (item) => !onIds.includes(item.id),
                          );
                          changeDraft([...next, ...untouched]);
                        }}
                        beforeSets={
                          <>
                            {editing.onPinOrderChange &&
                              isReleased("pins", navigation.released) && (
                                <EditablePins
                                  pins={pinsInOrder(
                                    pinRecords,
                                    editing.layout.pinIds ?? pinIds,
                                  )}
                                  onReorder={changePinOrder}
                                />
                              )}
                            {homeUpkeep}
                          </>
                        }
                        sets={setItems}
                        onApplySet={(id) => {
                          onTemplateChange?.(id, actionScope());
                        }}
                        onReset={resetEdit}
                        onCancel={cancelEdit}
                        onSave={saveEdit}
                      />
                    );
                  })()}
              </>
            )}
            {phone &&
              waitingAboveView &&
              canAnswer &&
              !offline &&
              !modal &&
              first &&
              reading("waiting", null).state === "ready" && (
                <Dock
                  className={css.homeDock}
                  variant="compact"
                  action={{
                    id: first.id,
                    heading: t("web.home.view.waitingHeading"),
                    actor: (
                      <Tile
                        aria-hidden="true"
                        size="sm"
                        tone={
                          widgetTint[
                            agentEntry(contributors, first.askerId)?.tint ?? 1
                          ]
                        }
                        letter={Array.from(first.who ?? first.asker)[0] ?? ""}
                      />
                    ),
                    title: first.question,
                    short: first.question,
                    subtitle:
                      receiptFor(first)?.text ??
                      t("web.home.view.waitingHeading"),
                    openLabel: first.options
                      ? t("web.home.widgets.answer")
                      : t("web.home.widgets.review"),
                    openDirect: () => {
                      openRequest(first);
                    },
                    actions: null,
                  }}
                />
              )}
          </>
        )}
      </div>
      {read && (
        <Drawer
          side="end"
          open
          onOpenChange={(open) => {
            if (!open) setRead(undefined);
          }}
        >
          <DrawerBackdrop />
          <DrawerContent
            className={css.panel}
            data-phone={phone || undefined}
            initialFocus="[data-home-panel-title]"
          >
            <header>
              <DrawerTitle tabIndex={-1} data-home-panel-title="">
                {readTitle}
              </DrawerTitle>
              {"kind" in read &&
                detailAccess(read).allowed &&
                !widgetActionsUnavailable(read.kind) && (
                  <WidgetOptions
                    title={readTitle}
                    spaces={
                      read.kind === "storage" || read.subjectSpaceId
                        ? []
                        : spaces
                    }
                    prefs={readPreferences}
                    savedScopes={read.scopes}
                    onPrefs={(preference) => {
                      changePreferences(read.itemId ?? read.kind, preference);
                    }}
                    {...widgetOptions(
                      t,
                      read.kind,
                      optionData,
                      format.compare,
                      {
                        fullList: true,
                        agentScope:
                          readPreferences.space === undefined
                            ? read.scopes
                            : readPreferences.space
                              ? [readPreferences.space]
                              : [],
                      },
                    )}
                  />
                )}
              <IconButton
                className={css.touchIcon}
                icon={X}
                label={t("web.home.view.close")}
                onClick={() => {
                  setRead(undefined);
                }}
              />
            </header>
            <div className={css.panelBody}>{renderView(read)}</div>
          </DrawerContent>
        </Drawer>
      )}
      {!unavailable && (!sheetRequest || activeQuestion) && (
        <OverlayPresence
          selection={
            activeQuestion
              ? {
                  request: activeQuestion,
                  actor: agentEntry(contributors, activeQuestion.askerId),
                  space: spaceFor(activeQuestion.target.spaceId),
                  held: receiptFor(activeQuestion),
                  href: permitted(
                    requestHref(activeQuestion),
                    undefined,
                    activeQuestion.target.spaceId,
                  ),
                }
              : undefined
          }
        >
          {(question, lifecycle) => (
            <QuestionSheet
              {...question}
              lifecycle={lifecycle}
              shortcuts={singleKeyShortcuts}
              navigation={navigation}
              onNavigate={navigation.onNavigate}
              onClose={() => {
                setSheetRequest(undefined);
              }}
              onAnswer={
                queue.onAnswer
                  ? (...args) => {
                      if (lifecycle.open) answer(...args);
                    }
                  : undefined
              }
            />
          )}
        </OverlayPresence>
      )}
      {review &&
        (knowledgeReview ? (
          <KnowledgeFocus
            key={review.id}
            review={knowledgeReview}
            phone={phone}
            onClose={closeReview}
            onEntry={(id) => {
              onOpenAddress(
                knowledgeReview.context.entryHref?.(id) ?? requestHref(review),
              );
            }}
            onComplete={(label) => {
              decideReview(review, "Reviewed", label);
            }}
          />
        ) : review.result && ResultReview ? (
          <ResultReview request={review} onClose={closeReview} />
        ) : (
          <RequestReview
            key={review.id}
            request={review}
            phone={phone}
            navigation={navigation}
            isDecisionAllowed={() => Boolean(canDecide && onReview)}
            decide={(verb, label, _held, details) => {
              decideReview(review, verb, label, details);
            }}
            render={({ title, evidence, actions }) => (
              <Drawer
                side="end"
                open
                onOpenChange={(open) => {
                  if (!open) closeReview();
                }}
              >
                <DrawerBackdrop />
                <DrawerContent
                  className={css.panel}
                  data-phone={phone || undefined}
                  initialFocus="[data-home-panel-title]"
                >
                  <header>
                    <DrawerTitle tabIndex={-1} data-home-panel-title="">
                      {title}
                    </DrawerTitle>
                    <IconButton
                      className={css.touchIcon}
                      icon={X}
                      label={t("web.home.view.close")}
                      onClick={closeReview}
                    />
                  </header>
                  <div className={css.panelBody}>{evidence}</div>
                  {actions && (
                    <footer className={css.panelFoot}>{actions}</footer>
                  )}
                </DrawerContent>
              </Drawer>
            )}
          />
        ))}
    </>
  );
}
