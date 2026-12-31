"use client";

import { useTranslations } from "#translator";
import { personLabel } from "@lorebay/ui/person-label";
import { Button } from "@lorebay/ui/button";
import {
  DisplayMenu,
  useDisplayChoice,
  type DisplayFact,
} from "@lorebay/ui/display-menu";
import type { FilterField, FilterSelections } from "@lorebay/ui/filter-bar";
import { matchesFoldedText, useFormats } from "@lorebay/ui/format";
import { GroupedList, GroupedListRow } from "@lorebay/ui/grouped-list";
import { IconButton } from "@lorebay/ui/icon-button";
import { Link } from "@lorebay/ui/link";
import type { Translate } from "@lorebay/ui/messages";
import { Notice } from "@lorebay/ui/notice";
import {
  PhoneSheet,
  PhoneSheetAction,
  PhoneSheetContent,
} from "@lorebay/ui/phone-sheet";
import type { DragPreview, ReviewMove } from "@lorebay/ui/review-drag";
import { Skeleton } from "@lorebay/ui/skeleton";
import { Face, ListToolbar } from "@lorebay/ui/space-list";
import { Tooltip, TooltipContent, TooltipTrigger } from "@lorebay/ui/tooltip";
import {
  Columns3,
  Ellipsis,
  List,
  Plus,
  SlidersHorizontal,
} from "lucide-react";
import { useContext, useRef, useState, type ReactNode } from "react";
import { isReleased } from "../../../../capabilities";
import { FrameWebBase, PhoneHeaderActions } from "../../../../shell/app-frame";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import { FrameOfflineNotice } from "../../../../shell/frame-offline-notice";
import {
  sceneRouteHref,
  sceneScopeKey,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import { OfflineNotice, PageListState } from "../../../../shell/state-view";
import { useWebSettings } from "../../../../shell/web-settings";
import type { FoldPreference, GroupBy } from "../tasks-board/tasks-board-view";
import { TasksBoardView } from "../tasks-board/tasks-board-view";
import { NewTaskSheet } from "./new-task-sheet";
import { localizedPeopleFind } from "./people-find";
import {
  isWaitingOnReader,
  parseBlockerText,
  spokenAgent,
  TaskAgent,
  taskFirstName,
  TaskMark,
  taskMarkVisual,
  taskStatusLabel,
  waitDurationOverDay,
} from "./task-appearance";
import {
  displayGroupOrder,
  groupLabel,
  order,
  sortTasksInDisplayGroup,
  taskActorKey,
  taskDisplayGroup,
  type Task,
  type TaskDisplayGroup,
  type TaskDisplaySort,
  type TaskGroup,
  type TaskResultBinding,
} from "./tasks-list-model";
import css from "./tasks-list-view.module.css";

export interface TasksListAddress {
  mode: "list" | "board" | "map";
  groupBy: GroupBy;
  query: string;
  filters: FilterSelections;
  sort: string;
  record?: string;
}

export interface TasksServedState {
  counts: Readonly<Partial<Record<TaskGroup, number>>>;
  displayCounts?: Readonly<Partial<Record<TaskDisplayGroup, number>>>;
  hasFailed?: boolean;
  more: ReadonlySet<TaskGroup>;
  filtered: boolean;
  loading?: TaskGroup;
  failed?: TaskGroup;
  /** Which display group should offer "Show more" / inline retry from server cursors. */
  moreByDisplay?: ReadonlySet<TaskDisplayGroup>;
  loadingDisplay?: TaskDisplayGroup;
  failedDisplay?: TaskDisplayGroup;
  onMoreDisplay?: (group: TaskDisplayGroup) => void;
  /** Where the unopened results past the first page are. */
  moreUnopened?: string;
  onMore: (group: TaskGroup) => void;
}

interface TasksListCommonProps extends SceneNavigation {
  phone: boolean;
  state?:
    | "ready"
    | "loading"
    | "error"
    | "offline"
    | "offline-empty"
    | "unknown"
    | "no-access";
  readOnly?: boolean;
  blockedReason?: string;
  readOnlyNotice?: ReactNode;
  spaceBanner?: ReactNode;
  reader: string;
  readerId?: string;
  tasks: readonly Task[];
  served?: TasksServedState;
  filterFields?: readonly FilterField[];
  sample?: readonly Task[];
  goals?: Readonly<Record<string, unknown>>;
  address: TasksListAddress;
  keptTask?: string;
  /** Explicit URL view override (e.g. ?view=list, ?view=board, ?view=map) that must not overwrite localStorage. */
  urlViewOverride?: "list" | "board" | "map";
  prompt?:
    | { kind: "copy"; label: string; text: string; soleAgentName?: string }
    | { kind: "connect"; onOpen: () => void };
  connect?: ReactNode;
  workspaceDock?: boolean;
  receipt?: string;
  dataChanges?: number;
  unseen?: ReadonlySet<string>;
  foldedResults?: readonly string[];
  viewed?: readonly TaskResultBinding[];
  checked?: Readonly<Record<string, readonly unknown[]>>;
  goal?: { key: string; title: string };
  map?: unknown;
  initialReviewExpanded?: boolean;
  initiallyFolded?: boolean;
  previewDrag?: DragPreview;
  settled?: string;
  canUseVerdicts?: boolean;
  renderRecord?: (task: Task, close: () => void) => ReactNode;
  renderRecordFooter?: (task: Task) => ReactNode;
  renderRecordActions?: (task: Task) => ReactNode;
  renderRowControls?: (task: Task) => ReactNode;
  onAddress: (
    address: TasksListAddress,
    options?: { clearUrlView?: boolean },
  ) => void;
  onOpen?: (id: string) => void;
  onAcceptBatch?: (results: readonly TaskResultBinding[]) => void;
  onChanges?: () => void;
  onRetry: () => void;
  onBack?: () => void;
}

interface TasksListBoardProps {
  agentNames: readonly string[];
  folds: FoldPreference;
  onFolds: (folds: FoldPreference) => void;
  onDecision: (id: string, move: ReviewMove, version: number) => void;
}

export type TasksListViewProps = TasksListCommonProps &
  (
    | ({ presentation?: "page" } & TasksListBoardProps)
    | ({ presentation: "side-panel" } & Partial<TasksListBoardProps>)
  );

const filterNames = {
  agent: "web.tasks.list.filterAgent",
  sponsor: "web.tasks.list.filterSponsor",
  goal: "web.tasks.list.filterGoal",
  review: "web.tasks.list.filterReview",
  group: "web.tasks.list.filterGroup",
  status: "web.tasks.list.filterStatus",
  vendor: "web.tasks.list.filterVendor",
  origin: "web.tasks.list.filterOrigin",
  quiet: "web.tasks.list.filterQuiet",
  blocked: "web.tasks.list.filterBlocked",
  incomplete: "web.tasks.list.filterIncomplete",
  age: "web.tasks.list.filterAge",
} as const;
type FilterKey = keyof typeof filterNames;
const filterKeys = Object.keys(filterNames) as FilterKey[];

export function taskFilterLabel(t: Translate, key: FilterKey) {
  return t(filterNames[key]);
}

function filterValue(task: Task, key: FilterKey) {
  switch (key) {
    case "agent":
      return task.agentId ?? taskActorKey(task);
    case "sponsor":
      return task.sponsorId ?? task.sponsor;
    case "goal":
      return task.goalId ?? task.goal ?? "unfiled";
    case "review":
      return ["to review", "returned", "accepted", "declined"].includes(
        task.status,
      )
        ? task.status
        : undefined;
    case "group":
      return task.group;
    case "status":
      return task.status;
    case "vendor":
      return task.agentInfo?.harness;
    case "origin":
      return task.origin;
    case "quiet":
      return task.status === "quiet" ? "quiet" : undefined;
    case "blocked":
      return task.blocker ? "blocked" : undefined;
    case "incomplete":
      return task.incomplete ? "incomplete" : undefined;
    case "age":
      return task.age;
  }
}

function filterOptionLabel(t: Translate, key: FilterKey, task: Task) {
  switch (key) {
    case "agent":
      return task.agent;
    case "sponsor":
      return personLabel(t, {
        name: task.sponsor,
        former: task.sponsorFormer,
      });
    case "goal":
      return (
        task.goalLabel ??
        (filterValue(task, key) === "unfiled"
          ? t("web.tasks.list.unfiled")
          : undefined)
      );
    case "group":
      return groupLabel(t, task.group);
    case "status":
    case "review":
      return taskStatusLabel(t, task.status);
    case "origin":
      return t("web.tasks.list.origin", { origin: task.origin ?? "" });
    case "quiet":
    case "blocked":
    case "incomplete":
      return taskFilterLabel(t, key);
    default:
      return undefined;
  }
}

function filterExamples(tasks: readonly Task[], key: FilterKey) {
  const examples = new Map<string, Task>();
  for (const task of tasks) {
    const value = filterValue(task, key);
    if (value && !examples.has(value)) examples.set(value, task);
  }
  return examples;
}

function matches(task: Task, filters: FilterSelections, search: string) {
  const match =
    !search.trim() ||
    [
      task.key,
      task.title,
      task.reason,
      task.agent,
      task.sponsor,
      task.goalLabel,
    ].some((text) => text !== undefined && matchesFoldedText(text, search));
  return (
    match &&
    filterKeys.every((key) => {
      const values = filters[key];
      const actual = filterValue(task, key);
      return !values?.length || values.some((value) => value === actual);
    })
  );
}

/** Kept exported for story helpers and paged task samples. */
export function orderedTasks(
  tasks: readonly Task[],
  address: Pick<TasksListAddress, "filters" | "query" | "sort">,
  reader: string,
  readerId?: string,
) {
  return tasks
    .filter((task) => matches(task, address.filters, address.query))
    .sort((a, b) => {
      if (address.sort === "oldest") return (b.minutes ?? 0) - (a.minutes ?? 0);
      if (address.sort === "newest")
        return (a.minutes ?? Infinity) - (b.minutes ?? Infinity);
      if (a.group !== b.group)
        return order.indexOf(a.group) - order.indexOf(b.group);
      if (a.group === "waiting" || a.group === "review") {
        return (
          Number(isWaitingOnReader(b, reader, readerId)) -
            Number(isWaitingOnReader(a, reader, readerId)) ||
          (b.minutes ?? 0) - (a.minutes ?? 0)
        );
      }
      return (a.minutes ?? Infinity) - (b.minutes ?? Infinity);
    });
}

const allowedViews = ["list", "board"] as const;
const allowedGroups = ["status", "goal", "agent"] as const;
const allowedSorts = ["longest_wait", "newest", "oldest"] as const;
const desktopFactIds = [
  "goal",
  "agentName",
  "doingNow",
  "forWhom",
  "lastChange",
  "done",
] as const;
const phoneFactIds = [
  "nothing",
  "goal",
  "agentName",
  "doingNow",
  "forWhom",
  "lastChange",
] as const;

const defaultDesktopChoice = {
  view: "list",
  group: "status",
  sort: "longest_wait",
  facts: {
    goal: false,
    agentName: false,
    doingNow: false,
    forWhom: false,
    lastChange: false,
    done: false,
  },
};

const defaultPhoneChoice = {
  view: "list",
  sort: "longest_wait",
  facts: {
    goal: false,
    agentName: false,
    doingNow: false,
    forWhom: false,
    lastChange: false,
    done: false,
  },
};

function rowWord(
  t: Translate,
  task: Task,
  readerId: string | undefined,
  phone: boolean,
): { text: string; tone: "attention" | "danger" | "quiet" } | undefined {
  const { visual } = taskMarkVisual(task, readerId);
  switch (visual) {
    case "question":
      return {
        text: phone
          ? t("web.tasks.rowWords.shortQuestion")
          : t("web.tasks.rowWords.asksQuestion"),
        tone: "attention",
      };
    case "approval":
      return {
        text: phone
          ? t("web.tasks.rowWords.shortApproval")
          : t("web.tasks.rowWords.asksApproval"),
        tone: "attention",
      };
    case "result":
      return {
        text: phone
          ? t("web.tasks.rowWords.shortResult")
          : t("web.tasks.rowWords.resultToCheck"),
        tone: "attention",
      };
    case "failed":
      return {
        text: phone
          ? t("web.tasks.rowWords.failed")
          : task.reason || t("web.tasks.rowWords.failed"),
        tone: "danger",
      };
    case "quiet": {
      if (phone) {
        return { text: t("web.tasks.rowWords.shortQuiet"), tone: "quiet" };
      }
      if (task.quietFlag) return { text: task.quietFlag, tone: "quiet" };
      if (task.age) {
        return {
          text: t("web.tasks.rowWords.quietFor", { age: task.age }),
          tone: "quiet",
        };
      }
      return { text: t("web.tasks.rowWords.shortQuiet"), tone: "quiet" };
    }
    case "blocked": {
      const parsed = parseBlockerText(task.blocker);
      const tone = parsed?.failed ? "danger" : "quiet";
      if (phone) {
        return { text: t("web.tasks.rowWords.shortBlocked"), tone };
      }
      return {
        text: parsed?.target
          ? t("web.tasks.rowWords.waitingOn", {
              name: `\u2068${parsed.target}\u2069`,
            })
          : t("web.tasks.rowWords.blocked"),
        tone,
      };
    }
    case "returned":
      return { text: t("web.tasks.rowWords.returned"), tone: "quiet" };
    case "waiting_other": {
      const recipient = task.waiter && taskFirstName(task.waiter);
      return {
        text: recipient
          ? t("web.tasks.rowWords.waitingOn", {
              name: `\u2068${recipient}\u2069`,
            })
          : t("web.tasks.appearance.waitingSomeone"),
        tone: "quiet",
      };
    }
    default:
      return undefined;
  }
}

function factText(
  id: string,
  task: Task,
  format: ReturnType<typeof useFormats>,
): string | undefined {
  switch (id) {
    case "goal":
      return task.goalLabel;
    case "agentName":
      return task.agentInfo ? task.agent : undefined;
    case "doingNow":
      return task.checkpoint?.headline;
    case "forWhom":
      return task.sponsor || undefined;
    case "lastChange":
      if (
        typeof task.lastActivityMinutes === "number" &&
        Number.isFinite(task.lastActivityMinutes)
      ) {
        return format.age(task.lastActivityMinutes);
      }
      return task.age;
    default:
      return undefined;
  }
}

function displayGroupTitle(t: Translate, group: TaskDisplayGroup) {
  switch (group) {
    case "waiting_on_you":
      return t("web.tasks.display.groupWaitingOnYou");
    case "needs_a_look":
      return t("web.tasks.display.groupNeedsALook");
    case "working":
      return t("web.tasks.display.groupWorking");
    case "planned":
      return t("web.tasks.display.groupPlanned");
    case "done":
      return t("web.tasks.display.groupDone");
  }
}

export function TasksListView(props: TasksListViewProps) {
  const t = useTranslations();
  const frameBase = useContext(FrameWebBase);
  const base = props.webBase ?? frameBase;
  const back = sceneRouteHref(base, props, "space") ? props.onBack : undefined;
  if (!sceneRouteHref(base, props, "tasks")) {
    return (
      <AddressStateView
        state="no-access"
        phone={props.phone}
        backLabel={t("web.tasks.list.back")}
        onBack={back}
      />
    );
  }
  const tasks = props.tasks.filter(
    ({ id, spaceId }) => id && spaceId === props.spaceId,
  );
  return (
    <ScopedTasksList
      key={sceneScopeKey(props, props.goal?.key)}
      {...props}
      webBase={base}
      tasks={tasks}
      onBack={back}
    />
  );
}

function ScopedTasksList(props: TasksListViewProps) {
  const {
    phone,
    webBase = "",
    navigation,
    state = "ready",
    blockedReason,
    readOnlyNotice,
    spaceBanner,
    reader,
    readerId,
    tasks,
    served,
    address,
    keptTask,
    urlViewOverride,
    prompt,
    receipt,
    dataChanges,
    goal,
    onAddress,
    onOpen,
    onChanges,
    onRetry,
    onBack,
  } = props;
  const t = useTranslations();
  const format = useFormats();
  const settings = useWebSettings();
  const searchAfter = settings.lists.searchAfter;
  const sidePanel = props.presentation === "side-panel";
  const boardReleased = isReleased("board", navigation.released);

  const [choice, updateChoice, resetChoice] = useDisplayChoice({
    listKind: phone ? "tasks.phone" : "tasks",
    person: readerId,
    defaults: phone ? defaultPhoneChoice : defaultDesktopChoice,
    allowedViews: boardReleased ? allowedViews : ["list"],
    allowedGroups,
    allowedSorts,
  });
  const phoneAlsoShow = phone
    ? ((
        ["goal", "agentName", "doingNow", "forWhom", "lastChange"] as const
      ).find((id) => Boolean(choice.facts[id])) ?? "nothing")
    : "nothing";
  const [phoneMoreOpen, setPhoneMoreOpen] = useState(false);
  const [displayOpen, setDisplayOpen] = useState(false);
  const [newTaskOpen, setNewTaskOpen] = useState(false);
  const pendingSheetRef = useRef<"display" | "newTask" | undefined>(undefined);
  const moreOriginRef = useRef<HTMLButtonElement>(null);
  const newTaskOriginRef = useRef<HTMLButtonElement>(null);

  const effectiveView: "list" | "board" =
    !boardReleased || sidePanel
      ? "list"
      : urlViewOverride === "list"
        ? "list"
        : urlViewOverride === "board"
          ? "board"
          : urlViewOverride === "map"
            ? "list"
            : choice.view === "board"
              ? "board"
              : address.mode === "board"
                ? "board"
                : "list";

  const effectiveGroup: GroupBy =
    urlViewOverride === "map"
      ? "goal"
      : choice.group === "goal" || choice.group === "agent"
        ? choice.group
        : address.groupBy !== "status"
          ? address.groupBy
          : "status";

  const effectiveSort: TaskDisplaySort =
    choice.sort === "newest" || choice.sort === "oldest"
      ? choice.sort
      : "longest_wait";

  const showDoneSwitch = Boolean(choice.facts.done);

  const totalCount = served
    ? Math.max(
        tasks.length,
        Object.values(served.counts).reduce<number>(
          (sum, count) => sum + count,
          0,
        ),
      )
    : tasks.length;

  const narrowed =
    Boolean(served?.filtered) ||
    Boolean(address.query.trim()) ||
    Object.values(address.filters).some((values) => values.length > 0);
  const long = totalCount > searchAfter;
  const [wasLong, setWasLong] = useState(long);
  if (long && !wasLong) setWasLong(true);
  const [wasNarrowed, setWasNarrowed] = useState(narrowed);
  if (narrowed && !wasNarrowed) setWasNarrowed(true);

  if (state === "unknown" || state === "no-access") {
    return (
      <AddressStateView
        state={state}
        phone={phone}
        backLabel={t("web.tasks.list.back")}
        onBack={onBack}
      />
    );
  }
  if (state === "offline-empty") {
    return <AddressStateView state="offline" phone={phone} onRetry={onRetry} />;
  }
  if (state === "error") {
    return (
      <section
        className={css.page}
        data-phone={phone || undefined}
        data-presentation={props.presentation ?? "page"}
        data-task-list=""
      >
        {!sidePanel && spaceBanner}
        <h1 className={css.visuallyHidden}>{t("web.tasks.list.title")}</h1>
        <div className={css.centeredState}>
          <PageListState
            pose="error"
            title={t("web.tasks.display.errorTitle")}
            line={t("web.tasks.display.errorLine")}
            action={{
              label: t("web.tasks.display.loadAgain"),
              onClick: onRetry,
            }}
          />
        </div>
      </section>
    );
  }
  if (state === "loading") {
    return (
      <section
        className={css.page}
        data-phone={phone || undefined}
        data-presentation={props.presentation ?? "page"}
        data-task-list=""
      >
        <div className={css.column}>
          {!sidePanel && spaceBanner}
          {!phone && !sidePanel && (
            <header className={css.header}>
              <h1 className={css.title}>{t("web.tasks.list.title")}</h1>
            </header>
          )}
          <div
            className={css.loadingSheet}
            role="status"
            aria-busy="true"
            aria-label={t("web.tasks.list.loading")}
          >
            {[1, 2, 3, 4, 5].map((row) => (
              <Skeleton key={row} shape="block" className={css.skeletonRow} />
            ))}
          </div>
        </div>
      </section>
    );
  }

  const unavailable =
    state !== "ready" ||
    props.readOnly ||
    Boolean(blockedReason) ||
    !navigation.permissions?.has("write_content");
  const canCreate = !sidePanel && !unavailable && Boolean(prompt);
  const openable = (key: string) =>
    Boolean(sceneRouteHref(webBase, props, "task", key));

  const groupFilter = order.find(
    (key) => key === address.filters.group?.at(-1),
  );
  const visibleDisplayGroups: readonly TaskDisplayGroup[] =
    groupFilter === "review" || (groupFilter === "waiting" && !served)
      ? ["waiting_on_you", "needs_a_look"]
      : groupFilter === "waiting"
        ? ["waiting_on_you"]
        : groupFilter === "failed" || groupFilter === "returned"
          ? ["needs_a_look"]
          : groupFilter === "canceled"
            ? ["done"]
            : groupFilter
              ? [groupFilter]
              : displayGroupOrder;
  const subGroupNarrowed =
    groupFilter === "returned" ||
    groupFilter === "review" ||
    groupFilter === "canceled" ||
    (groupFilter === "waiting" && !served);
  const explicitDoneFilter =
    groupFilter === "done" ||
    groupFilter === "canceled" ||
    address.filters.status?.some((v) => v === "done" || v === "canceled");
  const filteredTasks = served
    ? groupFilter
      ? tasks.filter((task) => task.group === groupFilter)
      : tasks
    : tasks.filter((task) => matches(task, address.filters, address.query));

  const byDisplay: Record<TaskDisplayGroup, Task[]> = {
    waiting_on_you: [],
    needs_a_look: [],
    working: [],
    planned: [],
    done: [],
  };
  for (const task of filteredTasks) {
    const bucket = served
      ? (task.displayGroup ?? taskDisplayGroup(task, readerId))
      : taskDisplayGroup(task, readerId);
    byDisplay[bucket].push(task);
  }
  if (!served || effectiveSort !== "longest_wait") {
    for (const key of displayGroupOrder) {
      byDisplay[key] = sortTasksInDisplayGroup(
        byDisplay[key],
        key,
        effectiveSort,
        format.compare,
      );
    }
  }

  const hasUnopened = byDisplay.done.some((task) => task.unopened);
  const hasPastDone = byDisplay.done.some((task) => task.pastDone);
  const hasSearchQuery = Boolean(address.query.trim());
  const onlyFinished =
    filteredTasks.length > 0 &&
    byDisplay.waiting_on_you.length === 0 &&
    byDisplay.needs_a_look.length === 0 &&
    byDisplay.working.length === 0 &&
    byDisplay.planned.length === 0 &&
    byDisplay.done.length > 0;
  const scopedDisplayCounts: Partial<Record<TaskDisplayGroup, number>> = {};
  for (const key of visibleDisplayGroups) {
    const count = subGroupNarrowed
      ? byDisplay[key].length
      : served?.displayCounts?.[key];
    if (count !== undefined) scopedDisplayCounts[key] = count;
  }
  const totalDoneCount = visibleDisplayGroups.includes("done")
    ? Math.max(scopedDisplayCounts.done ?? 0, byDisplay.done.length)
    : 0;
  const totalPlannedCount = visibleDisplayGroups.includes("planned")
    ? (scopedDisplayCounts.planned ?? byDisplay.planned.length)
    : 0;
  const visibleDoneCount: number | null = hasPastDone ? null : totalDoneCount;
  const showDoneGroup =
    visibleDisplayGroups.includes("done") &&
    (showDoneSwitch ||
      hasUnopened ||
      explicitDoneFilter ||
      hasSearchQuery ||
      onlyFinished);
  const openDoneByDefault =
    hasUnopened ||
    Boolean(explicitDoneFilter) ||
    hasSearchQuery ||
    onlyFinished;
  const hasServerRowsInClosed = totalPlannedCount > 0 || totalDoneCount > 0;

  const displayChanged = phone
    ? effectiveSort !== "longest_wait" ||
      phoneAlsoShow !== "nothing" ||
      showDoneSwitch
    : effectiveView !== "list" ||
      effectiveGroup !== "status" ||
      effectiveSort !== "longest_wait" ||
      Object.values(choice.facts).some(Boolean);

  const visibleFactIds =
    effectiveView === "board" ? (["goal", "done"] as const) : desktopFactIds;

  const desktopFacts: DisplayFact[] = visibleFactIds.map((id) => ({
    id,
    label:
      id === "goal"
        ? t("web.tasks.display.factGoal")
        : id === "agentName"
          ? t("web.tasks.display.factAgentName")
          : id === "doingNow"
            ? t("web.tasks.display.factDoingNow")
            : id === "forWhom"
              ? t("web.tasks.display.factForWhom")
              : id === "lastChange"
                ? t("web.tasks.display.factLastChange")
                : t("web.tasks.display.factDoneAndCanceled"),
    shown: Boolean(choice.facts[id]),
  }));

  const alsoShowOptions = phoneFactIds.map((id) => ({
    id,
    label:
      id === "nothing"
        ? t("web.tasks.display.factNothing")
        : id === "goal"
          ? t("web.tasks.display.factGoal")
          : id === "agentName"
            ? t("web.tasks.display.factAgentName")
            : id === "doingNow"
              ? t("web.tasks.display.factDoingNow")
              : id === "forWhom"
                ? t("web.tasks.display.factForWhom")
                : t("web.tasks.display.factLastChange"),
  }));

  const groupChoices = {
    options: [
      { id: "status", label: t("web.tasks.display.groupState") },
      { id: "goal", label: t("web.tasks.display.groupGoal") },
      { id: "agent", label: t("web.tasks.display.groupAgent") },
    ],
    value: effectiveGroup,
    onChange: (next: string) => {
      updateChoice({ group: next });
      if (next === "status" || next === "goal" || next === "agent") {
        onAddress({ ...address, groupBy: next }, { clearUrlView: true });
      }
    },
  };

  const sortChoices = {
    options: [
      { id: "longest_wait", label: t("web.tasks.display.sortLongestWait") },
      { id: "newest", label: t("web.tasks.display.sortNewest") },
      { id: "oldest", label: t("web.tasks.display.sortOldest") },
    ],
    value: effectiveSort,
    onChange: (next: string) => {
      updateChoice({ sort: next });
    },
  };

  const viewChoices = boardReleased
    ? {
        options: [
          { id: "list", label: t("web.tasks.list.list") },
          { id: "board", label: t("web.tasks.list.board") },
        ],
        value: effectiveView,
        onChange: (next: string) => {
          updateChoice({ view: next });
          if (next === "list" || next === "board") {
            onAddress({ ...address, mode: next }, { clearUrlView: true });
          }
        },
      }
    : undefined;

  const handleResetDisplay = () => {
    resetChoice();
    onAddress(
      { ...address, mode: "list", groupBy: "status" },
      { clearUrlView: true },
    );
  };

  const handleNewTaskClick = () => {
    if (!prompt) return;
    if (prompt.kind === "connect") {
      prompt.onOpen();
      return;
    }
    setNewTaskOpen(true);
  };

  const displayControl = !sidePanel && (
    <DisplayMenu
      presentation={phone ? "sheet" : "popover"}
      open={phone ? displayOpen : undefined}
      onOpenChange={phone ? setDisplayOpen : undefined}
      finalFocus={phone ? () => moreOriginRef.current : undefined}
      views={!phone ? viewChoices : undefined}
      groups={!phone ? groupChoices : undefined}
      sorts={sortChoices}
      alsoShow={
        phone
          ? {
              options: alsoShowOptions,
              value: phoneAlsoShow,
              onChange: (next) => {
                updateChoice({
                  facts: {
                    goal: next === "goal",
                    agentName: next === "agentName",
                    doingNow: next === "doingNow",
                    forWhom: next === "forWhom",
                    lastChange: next === "lastChange",
                  },
                });
              },
            }
          : undefined
      }
      facts={
        phone
          ? [
              {
                id: "done",
                label: t("web.tasks.display.factDoneAndCanceled"),
                shown: showDoneSwitch,
              },
            ]
          : desktopFacts
      }
      onFactChange={(id, shown) => {
        updateChoice({ facts: { [id]: shown } });
      }}
      changed={displayChanged}
      onReset={handleResetDisplay}
    />
  );

  const phoneMoreSheet = phone && !sidePanel && (
    <>
      <PhoneHeaderActions>
        <IconButton
          ref={moreOriginRef}
          icon={Ellipsis}
          label={t("web.tasks.display.listOptions")}
          aria-haspopup="dialog"
          onClick={() => {
            setPhoneMoreOpen(true);
          }}
        />
      </PhoneHeaderActions>
      <PhoneSheet
        open={phoneMoreOpen}
        onOpenChange={(nextOpen) => {
          setPhoneMoreOpen(nextOpen);
          if (!nextOpen && pendingSheetRef.current) {
            const next = pendingSheetRef.current;
            pendingSheetRef.current = undefined;
            requestAnimationFrame(() => {
              if (next === "display") setDisplayOpen(true);
              else handleNewTaskClick();
            });
          }
        }}
      >
        <PhoneSheetContent
          variant="anchored"
          title={t("web.tasks.display.listOptions")}
          finalFocus={() => moreOriginRef.current}
        >
          {canCreate && prompt && (
            <PhoneSheetAction
              icon={Plus}
              onClick={() => {
                pendingSheetRef.current = "newTask";
              }}
            >
              {prompt.kind === "connect"
                ? t("web.tasks.display.connectAi")
                : t("web.tasks.display.newTask")}
            </PhoneSheetAction>
          )}
          {boardReleased && (
            <PhoneSheetAction
              icon={effectiveView === "board" ? List : Columns3}
              onClick={() => {
                const next = effectiveView === "board" ? "list" : "board";
                setPhoneMoreOpen(false);
                updateChoice({ view: next });
                onAddress({ ...address, mode: next }, { clearUrlView: true });
              }}
            >
              {effectiveView === "board"
                ? t("web.tasks.list.list")
                : t("web.tasks.list.board")}
            </PhoneSheetAction>
          )}
          <PhoneSheetAction
            icon={SlidersHorizontal}
            onClick={() => {
              pendingSheetRef.current = "display";
            }}
          >
            {t("web.tasks.display.displayLabel")}
          </PhoneSheetAction>
        </PhoneSheetContent>
      </PhoneSheet>
    </>
  );

  const renderTrailing = (task: Task) => {
    if (phone) return undefined;
    const actorLabel = spokenAgent(t, task);
    if (task.agentInfo) {
      return (
        <Tooltip>
          <TooltipTrigger
            render={
              <span className={css.trailingAvatar} aria-label={actorLabel} />
            }
          >
            <TaskAgent name={task.agent} {...task.agentInfo} />
          </TooltipTrigger>
          <TooltipContent>{actorLabel}</TooltipContent>
        </Tooltip>
      );
    }
    return (
      <span className={css.trailingAvatar} aria-label={task.sponsor}>
        <Face name={task.sponsor || task.agent} size="sm" />
      </span>
    );
  };

  const renderRow = (task: Task) => {
    const word = rowWord(t, task, readerId, phone);
    const waitAge = waitDurationOverDay(task, format);
    const optionalFacts: ReactNode[] = [];
    if (!phone) {
      for (const id of [
        "goal",
        "agentName",
        "doingNow",
        "forWhom",
        "lastChange",
      ] as const) {
        if (!choice.facts[id]) continue;
        const value = factText(id, task, format);
        if (value) {
          optionalFacts.push(
            <span key={id} dir="auto">
              {value}
            </span>,
          );
        }
      }
    }
    const phoneExtraFact =
      phone && !word && phoneAlsoShow !== "nothing"
        ? factText(phoneAlsoShow, task, format)
        : undefined;
    const reasonNode = word ? (
      <span className={css.reasonLine} data-tone={word.tone}>
        <span dir="auto">{word.text}</span>
        {waitAge && <span className={css.waitAge}>{waitAge}</span>}
      </span>
    ) : phoneExtraFact ? (
      <span className={css.reasonLine} data-tone="quiet" dir="auto">
        {phoneExtraFact}
      </span>
    ) : undefined;
    const href = sceneRouteHref(webBase, props, "task", task.key);
    const isOpenable = openable(task.key);
    const canceledLabel =
      task.status === "canceled"
        ? t("web.tasks.appearance.status", { state: "canceled" })
        : undefined;
    return (
      <GroupedListRow
        key={task.id}
        data-row-id={task.id}
        phone={phone}
        mark={<TaskMark task={task} readerId={readerId} />}
        title={
          <span dir="auto">
            {task.title}
            {canceledLabel && (
              <span className={css.visuallyHidden}> {canceledLabel}</span>
            )}
          </span>
        }
        facts={optionalFacts}
        reason={reasonNode}
        trailing={renderTrailing(task)}
        kept={keptTask === task.key}
        selected={address.record === task.key}
        href={isOpenable ? href : undefined}
        onOpen={
          isOpenable && onOpen
            ? () => {
                onOpen(task.key);
              }
            : undefined
        }
      />
    );
  };

  const renderGroupFooter = (group: TaskDisplayGroup): ReactNode => {
    if (!visibleDisplayGroups.includes(group)) return undefined;
    const hasMore = served?.moreByDisplay?.has(group);
    const isLoading = served?.loadingDisplay === group;
    const isFailed = served?.failedDisplay === group;
    const inboxHref = group === "done" ? served?.moreUnopened : undefined;
    if (!hasMore && !isLoading && !isFailed && !inboxHref) return undefined;
    return (
      <div className={css.groupFooter}>
        {isFailed && (
          <Notice
            tone="danger"
            role="alert"
            action={
              served.onMoreDisplay
                ? {
                    label: t("web.tasks.display.loadAgain"),
                    onClick: () => {
                      served.onMoreDisplay?.(group);
                    },
                  }
                : undefined
            }
          >
            {t("web.tasks.list.failedMore")}
          </Notice>
        )}
        {hasMore && !isFailed && served?.onMoreDisplay && (
          <Button
            variant="ghost"
            size={phone ? "touch" : "sm"}
            loading={isLoading}
            onClick={() => {
              served.onMoreDisplay?.(group);
            }}
          >
            {t("web.tasks.display.showMore")}
          </Button>
        )}
        {inboxHref && (
          <Link href={inboxHref} className={css.inboxLink}>
            {t("web.tasks.list.moreInInbox")}
          </Link>
        )}
      </div>
    );
  };

  const baseFilterFields =
    props.filterFields?.map((field) =>
      field.id === "sponsor" && field.find
        ? { ...field, find: localizedPeopleFind(t, field.find) }
        : field,
    ) ??
    (!served
      ? (["agent", "sponsor", "goal", "group", "status"] as const)
          .filter((key) => key !== "goal" || !goal)
          .map((id) => ({
            id,
            label: taskFilterLabel(t, id),
            options: Array.from(filterExamples(tasks, id), ([value, task]) => ({
              value,
              label: filterOptionLabel(t, id, task),
              count: tasks.filter((item) => filterValue(item, id) === value)
                .length,
            })),
          }))
      : []);

  const hasGroupField = baseFilterFields.some((field) => field.id === "group");
  const filterFields = hasGroupField
    ? baseFilterFields
    : [
        ...baseFilterFields,
        {
          id: "group",
          label: taskFilterLabel(t, "group"),
          single: true,
          options: displayGroupOrder.flatMap((key) => {
            const count = served?.displayCounts?.[key] ?? byDisplay[key].length;
            const value: TaskGroup =
              key === "waiting_on_you"
                ? "waiting"
                : key === "needs_a_look"
                  ? "failed"
                  : key;
            if (!count && value !== groupFilter) return [];
            return [{ value, label: displayGroupTitle(t, key), count }];
          }),
        },
      ];

  const waitingTotal =
    scopedDisplayCounts.waiting_on_you ?? byDisplay.waiting_on_you.length;
  const waitingBadge =
    waitingTotal > 0
      ? format.number(waitingTotal, { useGrouping: false })
      : undefined;

  const groupedSheetGroups =
    effectiveGroup === "goal" || effectiveGroup === "agent"
      ? (() => {
          const activeItems = [
            ...byDisplay.waiting_on_you,
            ...byDisplay.needs_a_look,
            ...byDisplay.working,
            ...byDisplay.planned,
          ];
          const buckets = new Map<string, { label: string; items: Task[] }>();
          for (const task of activeItems) {
            const id =
              effectiveGroup === "goal"
                ? (task.goalId ?? "unfiled")
                : taskActorKey(task);
            const label =
              effectiveGroup === "goal"
                ? (task.goalLabel ?? t("web.tasks.list.unfiled"))
                : task.agent;
            const entry = buckets.get(id) ?? { label, items: [] };
            entry.items.push(task);
            buckets.set(id, entry);
          }
          const sorted = [...buckets.entries()].sort((a, b) => {
            if (a[0] === "unfiled") return 1;
            if (b[0] === "unfiled") return -1;
            return format.compare(a[1].label, b[1].label);
          });
          const activeFooters = (
            ["waiting_on_you", "needs_a_look", "working", "planned"] as const
          )
            .map((key) => ({ key, node: renderGroupFooter(key) }))
            .filter((entry) => entry.node !== undefined);
          const groups: {
            id: string;
            title: string;
            band: "header" | "closed";
            defaultOpen: boolean;
            collapsible: boolean;
            count?: number | null;
            rows: ReactNode[];
            footer?: ReactNode;
            showWhenEmpty?: boolean;
          }[] = sorted.map(([id, entry]) => ({
            id,
            title: entry.label,
            band: "header" as const,
            defaultOpen: true,
            collapsible: false,
            rows: entry.items.map(renderRow),
          }));
          if (activeFooters.length > 0) {
            const last = groups.at(-1);
            const footerNode = (
              <>
                {activeFooters.map(({ key, node }) => (
                  <div key={key}>{node}</div>
                ))}
              </>
            );
            if (last) {
              last.footer = footerNode;
            } else {
              groups.push({
                id: "more",
                title: t("web.tasks.list.title"),
                band: "header",
                defaultOpen: true,
                collapsible: false,
                rows: [],
                footer: footerNode,
                showWhenEmpty: true,
              });
            }
          }
          if (showDoneGroup) {
            const doneFooter = renderGroupFooter("done");
            groups.push({
              id: "done",
              title: displayGroupTitle(t, "done"),
              band: "closed",
              defaultOpen: openDoneByDefault,
              collapsible: true,
              count: visibleDoneCount,
              rows: byDisplay.done.map(renderRow),
              footer: doneFooter,
              showWhenEmpty: Boolean(visibleDoneCount || doneFooter),
            });
          }
          return groups;
        })()
      : visibleDisplayGroups
          .filter((key) => key !== "done" || showDoneGroup)
          .map((key) => {
            const items = byDisplay[key];
            const closed = key === "planned" || key === "done";
            const footer = renderGroupFooter(key);
            const count =
              key === "done"
                ? visibleDoneCount
                : key === "planned"
                  ? totalPlannedCount
                  : undefined;
            return {
              id: key,
              title: displayGroupTitle(t, key),
              band: closed ? ("closed" as const) : ("header" as const),
              defaultOpen: !closed || (key === "done" && openDoneByDefault),
              collapsible: closed,
              badgeCount: key === "waiting_on_you" ? waitingBadge : undefined,
              count,
              rows: items.map(renderRow),
              footer,
              showWhenEmpty: Boolean(count || footer),
            };
          });

  const boardFooters: Partial<Record<TaskDisplayGroup, ReactNode>> = {};
  for (const key of displayGroupOrder) {
    const node = renderGroupFooter(key);
    if (node) boardFooters[key] = node;
  }
  const isEmptySpace =
    !narrowed &&
    !served?.filtered &&
    filteredTasks.length === 0 &&
    !hasServerRowsInClosed &&
    !Object.keys(boardFooters).length;
  const showToolbar =
    !sidePanel && !isEmptySpace && (long || wasLong || narrowed || wasNarrowed);
  const isNoMatch =
    effectiveView === "board"
      ? filteredTasks.length === 0 &&
        !hasServerRowsInClosed &&
        !Object.keys(boardFooters).length
      : !groupedSheetGroups.some(
          ({ rows, footer, showWhenEmpty }) =>
            rows.length > 0 || Boolean(footer || showWhenEmpty),
        );

  return (
    <section
      className={css.page}
      data-phone={phone || undefined}
      data-view={effectiveView}
      data-presentation={props.presentation ?? "page"}
      data-task-list=""
    >
      {phoneMoreSheet}
      {phone && displayControl}
      {state === "offline" &&
        (sidePanel ? (
          <OfflineNotice onRetry={onRetry} />
        ) : (
          <FrameOfflineNotice />
        ))}
      {readOnlyNotice}
      {receipt && (
        <Notice tone="success" role="status">
          {receipt}
        </Notice>
      )}
      {isEmptySpace ? (
        <>
          {!sidePanel && spaceBanner}
          <h1 className={css.visuallyHidden}>{t("web.tasks.list.title")}</h1>
          <div className={css.centeredState}>
            <PageListState
              title={t("web.tasks.list.empty")}
              line={t("web.tasks.list.emptyLine")}
              action={
                canCreate && prompt
                  ? {
                      label:
                        prompt.kind === "connect"
                          ? t("web.tasks.display.connectAi")
                          : t("web.tasks.display.newTask"),
                      onClick: handleNewTaskClick,
                    }
                  : undefined
              }
            />
          </div>
        </>
      ) : (
        <div className={css.column}>
          {!sidePanel && spaceBanner}
          {!sidePanel &&
            (phone ? (
              <h1 className={css.visuallyHidden}>
                {t("web.tasks.list.title")}
              </h1>
            ) : (
              <header className={css.header}>
                <h1 className={css.title}>
                  {goal ? goal.title : t("web.tasks.list.title")}
                </h1>
                <div className={css.headerActions}>
                  {dataChanges ? (
                    <Button variant="secondary" size="md" onClick={onChanges}>
                      {t("web.tasks.list.changes", { count: dataChanges })}
                    </Button>
                  ) : null}
                  {displayControl}
                  {canCreate && prompt && (
                    <Button
                      ref={newTaskOriginRef}
                      variant="secondary"
                      size="md"
                      leadingIcon={Plus}
                      onClick={handleNewTaskClick}
                    >
                      {prompt.kind === "connect"
                        ? t("web.tasks.display.connectAi")
                        : t("web.tasks.display.newTask")}
                    </Button>
                  )}
                </div>
              </header>
            ))}

          {showToolbar && (
            <div className={css.toolbar} data-section-search="">
              <ListToolbar
                phone={phone}
                label={t("web.tasks.list.search")}
                query={address.query}
                onQueryChange={(query) => {
                  onAddress({ ...address, query });
                }}
                fields={filterFields}
                filters={address.filters}
                onFiltersChange={(filters) => {
                  onAddress({ ...address, filters });
                }}
              />
            </div>
          )}

          {isNoMatch ? (
            <div className={css.centeredState}>
              <PageListState
                pose="not-found"
                title={
                  hasSearchQuery
                    ? t("web.tasks.display.noMatchQueryTitle", {
                        query: address.query.trim(),
                      })
                    : t("web.tasks.display.noMatchFilterTitle")
                }
                line={
                  hasSearchQuery
                    ? t("web.tasks.display.noMatchQueryLine")
                    : t("web.tasks.display.noMatchFilterLine")
                }
                actionContent={
                  <Button
                    variant="secondary"
                    size={phone ? "touch" : "lg"}
                    onClick={() => {
                      onAddress({
                        ...address,
                        query: hasSearchQuery ? "" : address.query,
                        filters: hasSearchQuery ? address.filters : {},
                      });
                    }}
                  >
                    {hasSearchQuery
                      ? t("web.tasks.display.clearSearch")
                      : t("web.tasks.display.clearFilters")}
                  </Button>
                }
              />
            </div>
          ) : effectiveView === "board" ? (
            <TasksBoardView
              {...props}
              webBase={webBase}
              tasks={filteredTasks}
              groupBy={effectiveGroup}
              sort={effectiveSort}
              showGoal={Boolean(choice.facts.goal)}
              showDone={showDoneGroup}
              displayCounts={scopedDisplayCounts}
              hasFailed={
                visibleDisplayGroups.includes("needs_a_look") &&
                served?.hasFailed
              }
              served={Boolean(served)}
              currentReader={reader}
              currentReaderId={readerId}
              groupFooter={boardFooters}
              onOpen={(key) => {
                onOpen?.(key);
              }}
            />
          ) : (
            <GroupedList
              variant="sheet"
              phone={phone}
              headingLevel={2}
              groups={groupedSheetGroups}
            />
          )}
        </div>
      )}

      {prompt?.kind === "copy" && (
        <NewTaskSheet
          open={newTaskOpen}
          onOpenChange={setNewTaskOpen}
          phone={phone}
          text={prompt.text}
          soleAgentName={prompt.soleAgentName}
          finalFocus={() =>
            phone ? moreOriginRef.current : newTaskOriginRef.current
          }
        />
      )}
    </section>
  );
}
