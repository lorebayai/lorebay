"use client";

import { useFormats } from "@lorebay/ui/format";
import { LtrValue } from "@lorebay/ui/ltr-value";
import type { Translate } from "@lorebay/ui/messages";
import { matchesFoldedText } from "@lorebay/ui/format";
import { useTranslations } from "#translator";
import {
  Menu,
  MenuContent,
  MenuRadioGroup,
  MenuRadioItem,
  MenuTrigger,
} from "@lorebay/ui/menu";
import { ChevronDown } from "lucide-react";

import {
  NamedOrderMotion,
  motionReduced,
  sameFilters,
  scrollContainer,
  useNamedOrderMotion,
} from "../../../../shell/list-motion";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  sceneRouteHref,
  sceneScopeKey,
  viewStateKey,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import { isReleased } from "../../../../capabilities";
import { Skeleton } from "@lorebay/ui/skeleton";
import { Link } from "@lorebay/ui/link";
import { Button } from "@lorebay/ui/button";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { CapabilityLine } from "@lorebay/ui/capability-line";
import { CheckPipsTrack, type CheckPipState } from "@lorebay/ui/check-pips";
import type { FilterField, FilterSelections } from "@lorebay/ui/filter-bar";
import { Notice } from "@lorebay/ui/notice";
import type { DragPreview, ReviewMove } from "@lorebay/ui/review-drag";
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from "@lorebay/ui/segmented-control";
import {
  Dock,
  Group,
  Header,
  ListToolbar,
  RecordLayout,
  RecordPane,
  Row,
  RowGroup,
} from "@lorebay/ui/space-list";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import {
  PageListState,
  NoListMatches,
  OfflineNotice,
} from "../../../../shell/state-view";
import { FrameOfflineNotice } from "../../../../shell/frame-offline-notice";
import {
  useContext,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { keepTogether } from "../../space-words";
import { PromptCopyAction } from "../../prompt-copy-action";
import { BoardSort } from "../tasks-board/board-sort";
import { GoalMapView, type GoalMap } from "../tasks-board/goal-map-view";
import type { FoldPreference, GroupBy } from "../tasks-board/kanban-board";
import type { ShelfGoalRecord } from "../tasks-board/shelves";
import { TasksBoardView } from "../tasks-board/tasks-board-view";
import {
  isWaitingOnReader,
  isTaskStatus,
  oldestWait,
  singleQueueReviews,
  statusWord,
  localizedStatus,
  TaskAgent,
  TaskMark,
  taskTone,
  spokenAgent,
  taskFirstName,
  taskQuietWords,
  taskStatusLabel,
} from "./task-appearance";
import { localizedPeopleFind } from "./people-find";
import { ReviewTaskFold, TaskFold } from "./task-fold";
import {
  groupCode,
  groupLabel,
  order,
  subtaskRows,
  type Task,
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
  blockedReason?: string;
  readOnlyNotice?: ReactNode;
  spaceBanner?: ReactNode;
  reader: string;
  readerId?: string;
  tasks: readonly Task[];
  /** Server-paged groups: the server already filtered, ordered and counted. */
  served?: {
    counts: Readonly<Partial<Record<TaskGroup, number>>>;
    more: ReadonlySet<TaskGroup>;
    filtered: boolean;
    loading?: TaskGroup;
    failed?: TaskGroup;
    /** Where the unopened results past the first page are. */
    moreUnopened?: string;
    onMore: (group: TaskGroup) => void;
  };
  /** Filter fields the page builds; without it the view derives them from tasks. */
  filterFields?: readonly FilterField[];
  sample?: readonly Task[];
  goals?: Readonly<Record<string, ShelfGoalRecord>>;
  address: TasksListAddress;
  keptTask?: string;
  prompt?:
    | { kind: "copy"; label: string; text: string }
    | { kind: "connect"; onOpen: () => void };
  connect?: ReactNode;
  workspaceDock?: boolean;
  receipt?: string;
  dataChanges?: number;
  unseen?: ReadonlySet<string>;
  foldedResults?: readonly string[];
  viewed?: readonly TaskResultBinding[];
  checked?: Readonly<Record<string, readonly CheckPipState[]>>;
  /** Scopes the page to one goal; the caller passes only its tasks. */
  goal?: { key: string; title: string };
  map?: GoalMap;
  initialReviewExpanded?: boolean;
  initiallyFolded?: boolean;
  previewDrag?: DragPreview;
  settled?: string;
  canUseVerdicts?: boolean;
  renderRecord?: (task: Task, close: () => void) => ReactNode;
  renderRecordFooter?: (task: Task) => ReactNode;
  renderRecordActions?: (task: Task) => ReactNode;
  onAddress: (address: TasksListAddress) => void;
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

type TasksMode = TasksListAddress["mode"];

function TasksViewSwitch({
  phone,
  mode,
  board,
  map,
  onMode,
}: {
  phone: boolean;
  mode: TasksMode;
  board: boolean;
  map: boolean;
  onMode: (mode: TasksMode) => void;
}) {
  const t = useTranslations();
  const indicator = useRef<HTMLSpanElement>(null);
  const [pointerRequest, setPointerRequest] = useState<{
    from: TasksMode;
    to: TasksMode;
  }>();
  const slide = pointerRequest?.to === mode;

  useEffect(() => {
    if (!pointerRequest || mode === pointerRequest.from) return;
    const animation = slide ? indicator.current?.getAnimations()[0] : undefined;
    const clear = () => {
      setPointerRequest((current) =>
        current === pointerRequest ? undefined : current,
      );
    };
    void (animation?.finished ?? Promise.resolve()).then(clear, clear);
  }, [mode, pointerRequest, slide]);

  return (
    <SegmentedControl
      className={css.viewSwitch}
      data-phone={phone || undefined}
      data-slide={slide || undefined}
      size="page-action"
      aria-label={t("web.tasks.list.view")}
      value={mode}
      onValueChange={(value, details) => {
        if (
          (value !== "list" && value !== "board" && value !== "map") ||
          value === mode
        )
          return;
        const animate =
          ["mouse", "touch", "pen"].includes(details.source) &&
          !motionReduced() &&
          !indicator.current?.closest('[data-motion="reduce"]');
        setPointerRequest(animate ? { from: mode, to: value } : undefined);
        onMode(value);
      }}
    >
      <SegmentedControlIndicator
        ref={indicator}
        className={css.viewIndicator}
      />
      <SegmentedControlItem value="list">
        {t("web.tasks.list.list")}
      </SegmentedControlItem>
      {board && (
        <SegmentedControlItem value="board">
          {t("web.tasks.list.board")}
        </SegmentedControlItem>
      )}
      {map && (
        <SegmentedControlItem value="map">
          {t("web.tasks.list.map")}
        </SegmentedControlItem>
      )}
    </SegmentedControl>
  );
}

function TaskPromptAction({
  prompt,
  phone,
  primary,
  hidden,
  size = phone ? "page-action" : "lg",
  render,
}: {
  prompt: TasksListViewProps["prompt"];
  phone: boolean;
  primary: boolean;
  hidden?: boolean;
  size?: "page-action" | "touch" | "lg";
  render?: (action: ReactNode, fallback: ReactNode) => ReactNode;
}) {
  const t = useTranslations();
  const variant = primary ? "primary" : "secondary";
  const copy = prompt?.kind === "copy" ? prompt : undefined;
  return (
    <PromptCopyAction
      size={size}
      text={copy?.text}
      label={copy?.label}
      variant={variant}
      hidden={hidden}
      otherAction={
        prompt?.kind === "connect" && (
          <Button size={size} variant={variant} onClick={prompt.onOpen}>
            {t("web.tasks.list.connect")}
          </Button>
        )
      }
      fallbackLabel={t("web.tasks.list.copyFallback")}
      fallbackClassName={render ? css.headerFallback : css.promptFallback}
      render={render}
    />
  );
}

export function TaskPromptDock({
  prompt,
}: {
  prompt: NonNullable<TasksListViewProps["prompt"]>;
}) {
  return (
    <div className={css.workspaceDock}>
      <Dock>
        <TaskPromptAction prompt={prompt} phone primary />
      </Dock>
    </div>
  );
}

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
const taskSorts = (t: Translate) => [
  { value: "priority", label: t("web.tasks.list.priority") },
  { value: "newest", label: t("web.tasks.list.newest") },
  { value: "oldest", label: t("web.tasks.list.oldest") },
];
// The most rows a group shows at once; past it the list needs search and counts.
const pageRows = 20;

function PresetMenu({
  phone,
  value,
  onValue,
}: {
  phone: boolean;
  value: string | undefined;
  onValue: (group: TaskGroup | undefined) => void;
}) {
  const t = useTranslations();
  const presets = [
    { value: "active", label: t("web.tasks.list.active") },
    { value: "done", label: groupLabel(t, "done") },
    { value: "canceled", label: groupLabel(t, "canceled") },
  ];
  return (
    <Menu presentation={phone ? "sheet" : "popover"}>
      <MenuTrigger
        render={
          <Button
            variant="secondary"
            size={phone ? "touch" : "md"}
            trailingIcon={ChevronDown}
          />
        }
      >
        {
          (presets.find((preset) => preset.value === value) ?? presets[0])
            ?.label
        }
      </MenuTrigger>
      <MenuContent aria-label={t("web.tasks.list.tasksShown")}>
        <MenuRadioGroup
          value={value ?? ""}
          onValueChange={(next) => {
            onValue(next === "done" || next === "canceled" ? next : undefined);
          }}
        >
          {presets.map((preset) => (
            <MenuRadioItem
              key={preset.value}
              value={preset.value}
              closeOnSelect
            >
              {preset.label}
            </MenuRadioItem>
          ))}
        </MenuRadioGroup>
      </MenuContent>
    </Menu>
  );
}

export function taskFilterLabel(t: Translate, key: FilterKey) {
  return t(filterNames[key]);
}

const waiterIdPrefix = "waiting:";
const waitRequestPrefix = "waiting-request:";

type Wait = {
  task: Task;
  pair: string;
  recipient?: string;
  revision: number;
  value: string;
};

type WaitingFilters = {
  tasks: readonly Task[];
  readerId?: string;
  requests: ReadonlyMap<string, Wait>;
  byTask: ReadonlyMap<string, string>;
  active: ReadonlySet<string>;
  labels: ReadonlyMap<string, string>;
  aliases: ReadonlyMap<string, string>;
  recipients: ReadonlyMap<string, string>;
};

function waitingFilters(
  tasks: readonly Task[],
  readerId?: string,
  previous?: WaitingFilters,
): WaitingFilters {
  const groups = new Map<string, Wait[]>();
  const introductions = new Map<string, Set<string>>();
  for (const task of tasks) {
    if (task.status !== "waiting") continue;
    const request = task.requests?.find(({ blocking }) => blocking !== false);
    const pair = viewStateKey(task.id, request?.id);
    const prior =
      previous?.readerId === readerId
        ? previous?.requests.get(pair)
        : undefined;
    const confirmed =
      task.waiterId ??
      (request?.forReader && !task.requestAssignment && !task.passedOn
        ? readerId
        : undefined);
    const same =
      prior &&
      prior.task.requestAssignment === task.requestAssignment &&
      prior.task.passedOn === task.passedOn &&
      ((confirmed && confirmed === prior.recipient) ||
        (task.waiter === prior.task.waiter &&
          (!confirmed || !prior.recipient) &&
          !(
            request?.forReader === false &&
            readerId &&
            prior.recipient === readerId
          )));
    const recipient =
      confirmed ?? (same && request ? prior.recipient : undefined);
    if (!recipient && !task.waiter) continue;
    const continuous = same && (!prior.recipient || recipient);
    const group = recipient
      ? waiterIdPrefix + recipient
      : viewStateKey(task.waiter);
    const revision = prior ? prior.revision + Number(!continuous) : 0;
    const value = continuous
      ? prior.value
      : waitRequestPrefix + viewStateKey(pair, revision);
    const members = groups.get(group) ?? [];
    members.push({ task, pair, recipient, revision, value });
    groups.set(group, members);
    const destinations = introductions.get(value) ?? new Set<string>();
    destinations.add(group);
    introductions.set(value, destinations);
  }
  const requests = new Map<string, Wait>();
  const byTask = new Map<string, string>();
  const labels = new Map<string, string>();
  const aliases = new Map<string, string>();
  const recipients = new Map<string, string>();
  for (const [group, members] of groups) {
    const compatible = members.filter(
      ({ value }) => introductions.get(value)?.size === 1,
    );
    const confirmedGroup = group.startsWith(waiterIdPrefix);
    const established = confirmedGroup
      ? previous?.aliases.get(group)
      : undefined;
    const surviving = compatible.filter(
      (member) => previous?.requests.get(member.pair)?.value === member.value,
    );
    // A request-backed option keeps its checkbox when that request gains a recipient ID.
    const requestOptions = surviving.filter((member) =>
      member.value.startsWith(waitRequestPrefix),
    );
    const value =
      requestOptions.find(({ value }) => value === established)?.value ??
      requestOptions[0]?.value ??
      surviving[0]?.value ??
      (confirmedGroup
        ? group
        : waitRequestPrefix +
          viewStateKey(
            ...members
              .map(({ pair, revision }) => viewStateKey(pair, revision))
              .sort(),
          ));
    if (confirmedGroup) {
      aliases.set(group, value);
      recipients.set(value, group);
    }
    for (const member of compatible) aliases.set(member.value, value);
    for (const member of members) {
      requests.set(member.pair, { ...member, value });
      byTask.set(member.task.id, value);
      if (member.task.waiter) labels.set(value, member.task.waiter);
    }
  }
  return {
    tasks,
    readerId,
    requests,
    byTask,
    active: new Set(byTask.values()),
    labels,
    aliases,
    recipients,
  };
}

function waitingAddress(filters: FilterSelections, waiting: WaitingFilters) {
  return filters.status
    ? {
        ...filters,
        status: [
          ...new Set(
            filters.status.map(
              (value) => waiting.recipients.get(value) ?? value,
            ),
          ),
        ],
      }
    : filters;
}

function reconcileWaitingFilters(
  filters: FilterSelections,
  waiting: WaitingFilters,
  restore = false,
) {
  const { status } = filters;
  if (!status?.length) return filters;
  const current = [
    ...new Set(
      status.flatMap((value) => {
        if (waiting.active.has(value)) return [value];
        if (
          value.startsWith(waiterIdPrefix) ||
          value.startsWith(waitRequestPrefix)
        )
          return (restore ? waiting.aliases.get(value) : undefined) ?? [];
        return value;
      }),
    ),
  ];
  return current.length === status.length &&
    current.every((value, index) => value === status[index])
    ? filters
    : { ...filters, status: current };
}

function filterValue(task: Task, key: FilterKey, waiting?: WaitingFilters) {
  switch (key) {
    case "agent":
      return task.agent;
    case "sponsor":
      return task.sponsor;
    case "goal":
      return task.goal ?? task.goalLabel ?? "Unfiled";
    case "review":
      return ["to review", "returned", "accepted", "declined"].includes(
        task.status,
      )
        ? task.status
        : undefined;
    case "group":
      return task.group;
    case "status":
      return (
        waiting?.byTask.get(task.id) ??
        (task.status === "delivered" ? "done" : task.status)
      );
    case "vendor":
      return task.agentInfo?.harness;
    case "origin":
      return task.origin;
    case "quiet":
      return task.status === "quiet" ? "Quiet" : undefined;
    case "blocked":
      return task.blocker ? "Blocked by a task" : undefined;
    case "incomplete":
      return task.incomplete ? "Record incomplete" : undefined;
    case "age":
      return task.age;
  }
}
function filterOptionLabel(t: Translate, key: FilterKey, task: Task) {
  switch (key) {
    case "goal":
      return (
        task.goalLabel ??
        (filterValue(task, key) === "Unfiled"
          ? t("web.tasks.list.unfiled")
          : undefined)
      );
    case "group":
      return groupLabel(t, task.group);
    case "status":
    case "review":
      return task.status === "waiting" && task.waiter
        ? t("web.tasks.appearance.waitingFor", {
            name: `\u2068${task.waiter}\u2069`,
          })
        : taskStatusLabel(t, task.status);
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

function filterExamples(
  tasks: readonly Task[],
  key: FilterKey,
  waiting: WaitingFilters,
) {
  const examples = new Map<string, Task>();
  for (const task of tasks) {
    const value = filterValue(task, key, waiting);
    const previous = value ? examples.get(value) : undefined;
    if (
      value &&
      (!previous ||
        (key === "goal" &&
          goalFilterKey(task) === value &&
          goalFilterKey(previous) !== value))
    ) {
      examples.set(value, task);
    }
  }
  return examples;
}

function goalFilterKey({ goal, goalLabel }: Task) {
  return goal ?? (goalLabel ? undefined : "Unfiled");
}

function goalFilterKeys(tasks: readonly Task[]) {
  return new Set(tasks.map(goalFilterKey).filter((key) => key !== undefined));
}

function normalizedFilters(
  filters: FilterSelections,
  tasks: readonly Task[],
  waiting?: WaitingFilters,
) {
  const group = [
    ...new Set(filters.group?.flatMap((value) => groupCode(value) ?? [])),
  ];
  const selected: Record<string, readonly string[]> = {
    ...(waiting ? reconcileWaitingFilters(filters, waiting, true) : filters),
    ...(filters.group ? { group } : {}),
  };

  for (const key of ["status", "review"] as const) {
    const values = selected[key];
    if (!values) continue;
    selected[key] = [
      ...new Set(
        values.flatMap((value) => {
          const codes = tasks.flatMap((task) => {
            const code = filterValue(task, key, waiting);
            return code && statusWord(task) === value ? [code] : [];
          });
          if (codes.length) return codes;
          return waiting &&
            key === "status" &&
            !waiting.active.has(value) &&
            !isTaskStatus(value)
            ? []
            : [value];
        }),
      ),
    ];
  }
  return selected;
}

function matches(
  task: Task,
  filters: FilterSelections,
  search: string,
  goalKeys: ReadonlySet<string>,
  waiting: WaitingFilters,
) {
  const match = [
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
      const actual = filterValue(task, key, waiting);
      return (
        !values?.length ||
        values.some((value) => {
          if (key === "goal" && goalKeys.has(value))
            return value === goalFilterKey(task);
          return (
            value === actual || (key === "goal" && value === task.goalLabel)
          );
        })
      );
    })
  );
}
export function orderedTasks(
  tasks: readonly Task[],
  address: Pick<TasksListAddress, "filters" | "query" | "sort">,
  reader: string,
  readerId?: string,
) {
  const waiting = waitingFilters(tasks, readerId);
  return sortTasks(
    tasks,
    { ...address, filters: normalizedFilters(address.filters, tasks, waiting) },
    reader,
    readerId,
    waiting,
  );
}

function sortTasks(
  tasks: readonly Task[],
  address: Pick<TasksListAddress, "filters" | "query" | "sort">,
  reader: string,
  readerId: string | undefined,
  waiting: WaitingFilters,
) {
  const { filters, query: search } = address;
  const goalKeys = goalFilterKeys(tasks);
  return tasks
    .filter((task) => matches(task, filters, search, goalKeys, waiting))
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
function rowReason(t: Translate, task: Task) {
  if (task.status === "returned") {
    if (task.reviewActor)
      return t("web.tasks.list.returned", {
        actor: `\u2068${taskFirstName(task.reviewActor)}\u2069`,
        version: task.version ?? 1,
        reason: `\u2068${task.reviewReason ?? task.reason}\u2069`,
      });
    return task.reviewReason ?? task.reason;
  }
  if (task.status === "quiet") {
    const reason = task.checkpoint?.headline ?? task.reason;
    return reason === taskQuietWords(task) ? "" : reason;
  }
  return task.reason;
}
function RecordTitle({ task }: { task: Task }) {
  return task.titleParts ? (
    <>
      {task.titleParts.map(({ text, lang }, index) => (
        <span key={index} lang={lang}>
          {text}
        </span>
      ))}
    </>
  ) : (
    task.title
  );
}

function PagedRows({
  rows,
  row,
  phone,
  pageSource,
  queryKey,
  reviewFold,
  total,
  more,
  loading,
  failed,
  onNext,
}: {
  rows: readonly Task[];
  row: (task: Task) => ReactNode;
  phone: boolean;
  pageSource?: object;
  queryKey?: string;
  reviewFold?: { defaultOpen?: boolean; oldestFirst?: boolean };
  total?: number;
  more?: boolean;
  loading?: boolean;
  failed?: boolean;
  onNext?: () => void;
}) {
  const t = useTranslations();
  const [request, setRequest] = useState({
    source: pageSource,
    query: queryKey,
    starts: [0],
  });
  const requested =
    request.source === pageSource && request.query === queryKey
      ? request.starts
      : [0];
  // Pages start where the last one ended: `rows` can hold fewer than the group has loaded.
  const starts = requested.filter((from) => !from || from < rows.length);
  const start = starts.at(-1) ?? 0;
  const end = Math.min(start + 20, rows.length);
  const count = Math.max(total ?? 0, rows.length);
  const nextLoaded = end < rows.length;
  function show(starts: number[]) {
    setRequest({ source: pageSource, query: queryKey, starts });
  }
  function showNext() {
    if (end > start) show([...starts, end]);
    if (!nextLoaded) onNext?.();
  }
  // Every loaded row can be drawn above the fold these pages sit in; open on the next ones.
  const empty = !rows.length && more && !loading && !failed;
  useEffect(() => {
    if (empty) onNext?.();
  }, [empty, onNext]);
  const size = phone ? "touch" : "lg";
  const content = (
    <>
      {rows.slice(start, end).map(row)}
      {(count > 20 || more || starts.length > 1) && (
        <nav className={css.pager} aria-label={t("web.tasks.list.pager")}>
          <Button
            size={size}
            disabled={starts.length === 1}
            focusableWhenDisabled
            onClick={() => {
              show(starts.slice(0, -1));
            }}
          >
            {t("web.tasks.list.previous")}
          </Button>
          <span role="status">
            {end > start &&
              t("web.tasks.list.pageRange", {
                start: start + 1,
                end,
                count,
              })}
          </span>
          <Button
            data-testid="task-page-next"
            size={size}
            disabled={!nextLoaded && !more}
            focusableWhenDisabled
            loading={loading && !nextLoaded}
            onClick={showNext}
          >
            {t("web.tasks.list.next")}
          </Button>
        </nav>
      )}
      {failed && !nextLoaded && (
        <Notice
          tone="danger"
          role="alert"
          data-testid="task-page-failed"
          className={css.pageFailed}
          action={
            onNext
              ? { label: t("web.tasks.list.retry"), onClick: showNext }
              : undefined
          }
        >
          {t("web.tasks.list.failedMore")}
        </Notice>
      )}
    </>
  );
  return reviewFold ? (
    <ReviewTaskFold
      defaultOpen={reviewFold.defaultOpen}
      more={Math.max(0, count - 2)}
      oldestFirst={reviewFold.oldestFirst}
      onOpenChange={(open) => {
        if (!open) show([0]);
      }}
    >
      {content}
    </ReviewTaskFold>
  ) : (
    content
  );
}

export function TasksListView(props: TasksListViewProps) {
  const t = useTranslations();
  const frameBase = useContext(FrameWebBase);
  const base = props.webBase ?? frameBase;
  const back = sceneRouteHref(base, props, "space") ? props.onBack : undefined;
  if (!sceneRouteHref(base, props, "tasks"))
    return (
      <AddressStateView
        state="no-access"
        phone={props.phone}
        backLabel={t("web.tasks.list.back")}
        onBack={back}
      />
    );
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
    sample = [],
    goals,
    keptTask,
    prompt,
    connect,
    workspaceDock,
    receipt,
    dataChanges,
    unseen,
    foldedResults = [],
    viewed,
    checked,
    goal,
    map,
    initialReviewExpanded,
    initiallyFolded,
    previewDrag,
    settled,
    canUseVerdicts,
    renderRecord,
    renderRecordFooter,
    renderRecordActions,
    onAddress: publishAddress,
    onOpen,
    onAcceptBatch,
    onChanges,
    onRetry,
    onBack,
  } = props;
  const [snapshot, setSnapshot] = useState(() =>
    waitingFilters(tasks, readerId),
  );
  const waiting =
    snapshot.tasks === tasks && snapshot.readerId === readerId
      ? snapshot
      : waitingFilters(tasks, readerId, snapshot);
  if (waiting !== snapshot) setSnapshot(waiting);
  const filters = normalizedFilters(
    props.address.filters,
    tasks,
    served ? undefined : waiting,
  );
  const address = { ...props.address, filters };
  const [recentWaiters] = useState(() => new Map<string, string>());
  function onAddress(next: TasksListAddress) {
    publishAddress(
      served
        ? next
        : { ...next, filters: waitingAddress(next.filters, waiting) },
    );
  }
  useEffect(() => {
    for (const [value, name] of waiting.labels) recentWaiters.set(value, name);
    if (served || state !== "ready") return;
    const current = waitingAddress(filters, waiting);
    if (!sameFilters(current, props.address.filters))
      publishAddress({ ...props.address, filters: current });
  }, [
    filters,
    props.address,
    publishAddress,
    recentWaiters,
    served,
    state,
    waiting,
  ]);
  const t = useTranslations();
  const format = useFormats();
  const sidePanel = props.presentation === "side-panel";
  const boardReleased = !served && isReleased("board", navigation.released);
  const mapReleased = !served && isReleased("goal_map", navigation.released);
  const mapAvailable =
    !sidePanel && state !== "error" && mapReleased && !!goal && !!map;
  const mapped = mapAvailable && address.mode === "map";
  const board = !sidePanel && boardReleased && address.mode === "board";
  const viewMode = mapped ? "map" : board ? "board" : "list";
  const title = goal
    ? t("web.tasks.list.forGoal", {
        key: `\u2066${goal.key}\u2069`,
        title: `\u2068${goal.title}\u2069`,
      })
    : t("web.tasks.list.title");
  const surface = {
    className: css.page,
    "data-phone": phone || undefined,
    "data-presentation": props.presentation ?? "page",
    "data-task-list": "",
  };
  const page = useRef<HTMLElement>(null);
  const noMatches = useRef<HTMLDivElement>(null);
  const positions = useRef(new Map<TasksMode, number>());
  const restore = useRef<{ from: TasksMode; to: TasksMode } | undefined>(
    undefined,
  );
  const origin = useRef<HTMLElement>(null);
  const acceptedBatches = useRef(new Set<string>());
  const [submittedBatch, setSubmittedBatch] = useState<string>();
  const {
    list: orderList,
    intent: orderIntent,
    select: selectOrder,
  } = useNamedOrderMotion(address.sort);
  const long = order.some(
    (key) =>
      Math.max(
        served?.counts[key] ?? 0,
        tasks.filter((task) => task.group === key && !task.pastDone).length,
      ) > pageRows,
  );
  const narrowed =
    !!served?.filtered ||
    !!address.query ||
    Object.values(address.filters).some((values) => values.length > 0);
  // The controls stay once drawn, so clearing a search can't remove the field in use.
  const [wasLong, setWasLong] = useState(long);
  if (long && !wasLong) setWasLong(true);
  const [wasNarrowed, setWasNarrowed] = useState(narrowed);
  if (narrowed && !wasNarrowed) setWasNarrowed(true);

  // The Board sizes itself in a child layout effect before the page restores its position.
  useLayoutEffect(() => {
    const request = restore.current;
    if (!request || viewMode === request.from) return;
    restore.current = undefined;
    if (viewMode !== request.to || !page.current) return;
    const top =
      positions.current.get(request.to) ?? positions.current.get(request.from);
    if (top === undefined) return;
    const scroller = scrollContainer(page.current);
    if (scroller && scroller.scrollHeight > scroller.clientHeight)
      scroller.scrollTo({ top, behavior: "instant" });
  }, [viewMode]);

  if (state === "unknown" || state === "no-access")
    return (
      <AddressStateView
        state={state}
        phone={phone}
        backLabel={t("web.tasks.list.back")}
        onBack={onBack}
      />
    );
  if (state === "offline-empty")
    return <AddressStateView state="offline" phone={phone} onRetry={onRetry} />;
  if (state === "loading")
    return (
      <section {...surface}>
        {!sidePanel && <Header title={title} />}
        <div
          role="status"
          aria-busy="true"
          aria-label={t("web.tasks.list.loading")}
        >
          {[1, 2, 3].map((row) => (
            <Skeleton key={row} shape="block" />
          ))}
        </div>
      </section>
    );

  const unavailable =
    state !== "ready" ||
    !!blockedReason ||
    !navigation.permissions?.has("write_content");
  const canOpen = (key: string) =>
    Boolean(sceneRouteHref(webBase, props, "task", key));
  const size = phone ? "touch" : "lg";
  const selected = sidePanel
    ? undefined
    : tasks.find(({ key }) => key === address.record && canOpen(key));
  const search = address.query;
  const servedSearch =
    served && /\P{White_Space}/u.test(address.query)
      ? address.query
      : undefined;
  const goalKeys = goalFilterKeys(tasks);
  const group = groupCode(address.filters.group?.at(-1));
  const activeGroupShortcut =
    address.filters.group?.length === 1 ? group : undefined;
  const ordered = served
    ? group
      ? tasks.filter((task) => task.group === group)
      : tasks
    : sortTasks(tasks, address, reader, readerId, waiting);
  const folded = ordered.filter(({ key }) => foldedResults.includes(key));
  const under = subtaskRows(
    ordered.filter(({ key }) => !foldedResults.includes(key)),
  );
  const nested = new Set([...under.values()].flat());
  const groupCounts = order.flatMap((key) => {
    const loaded = (served ? tasks : ordered).filter(
      ({ group }) => group === key,
    ).length;
    const number = Math.max(served?.counts[key] ?? 0, loaded);
    return number ? [{ key, number }] : [];
  });
  const waitingTasks = tasks.filter(({ group }) => group === "waiting");
  const allOnReader =
    waitingTasks.length > 0 &&
    waitingTasks.length >= (served?.counts.waiting ?? 0) &&
    waitingTasks.every((task) => isWaitingOnReader(task, reader, readerId));
  const heading = (key: TaskGroup) =>
    key === "waiting" && allOnReader
      ? t("web.tasks.list.waitingOnYou")
      : groupLabel(t, key);
  const presetHeld =
    group === "done" ? "done" : group === "canceled" ? "canceled" : undefined;
  const paged = long || wasLong;
  const toolbar =
    sidePanel || board || paged || narrowed || wasNarrowed || !!group;
  const strip = sidePanel ? phone : board || paged || !!group;
  const stripCounts = board
    ? groupCounts
    : groupCounts.filter(({ key }) => key !== "done" && key !== "canceled");
  function setPreset(preset: TaskGroup | undefined) {
    onAddress({
      ...address,
      filters: {
        ...address.filters,
        group: preset ? [preset] : [],
      },
    });
  }
  function setGroup(group: TaskGroup) {
    onAddress({
      ...address,
      filters: {
        ...address.filters,
        group: activeGroupShortcut === group ? [] : [group],
      },
    });
  }
  function open(key: string) {
    if (!canOpen(key) || !tasks.some((task) => task.key === key)) return;
    if (!sidePanel) {
      origin.current =
        document.activeElement instanceof HTMLElement
          ? document.activeElement
          : null;
      onAddress({ ...address, record: key });
    }
    onOpen?.(key);
  }
  function close() {
    onAddress({ ...address, record: undefined });
    requestAnimationFrame(() => origin.current?.focus({ preventScroll: true }));
  }
  function row(task: Task): ReactNode {
    const subtasks = under.get(task.id);
    if (!subtasks) return taskRecordRow(task);
    return (
      <div key={task.key}>
        {taskRecordRow(task)}
        <div className={css.subtasks}>
          <TaskFold
            label={t("web.tasks.list.subtasks", { count: subtasks.length })}
          >
            {subtasks.map(row)}
          </TaskFold>
        </div>
      </div>
    );
  }
  function taskRecordRow(task: Task) {
    const reason = rowReason(t, task);
    return (
      <Row
        key={task.key}
        leading={<TaskAgent name={task.agent} {...task.agentInfo} />}
        title={
          <>
            <RecordTitle task={task} />
            <VisuallyHidden> {spokenAgent(t, task)}</VisuallyHidden>
          </>
        }
        reason={
          reason && (
            <span className={css.taskReason}>{keepTogether(reason)}</span>
          )
        }
        wrapReason
        status={localizedStatus(t, task, reader, readerId)}
        age={taskQuietWords(task) ? undefined : task.age}
        tone={taskTone(task)}
        selected={selected?.key === task.key}
        kept={selected?.key !== task.key && keptTask === task.key}
        href={sceneRouteHref(webBase, props, "task", task.key)}
        onOpen={
          canOpen(task.key)
            ? () => {
                open(task.key);
              }
            : undefined
        }
      />
    );
  }
  const availablePrompt = !mapped && !unavailable ? prompt : undefined;
  const filterFields =
    props.filterFields?.map((field) =>
      field.id === "sponsor" && field.find
        ? { ...field, find: localizedPeopleFind(t, field.find) }
        : field,
    ) ??
    (!served
      ? filterKeys
          .filter((key) => key !== "goal" || !goal)
          .map((id) => {
            const options = Array.from(
              filterExamples(tasks, id, waiting),
              ([value, task]) => ({
                value,
                label: filterOptionLabel(t, id, task),
                count: tasks.filter((task) =>
                  matches(task, { [id]: [value] }, search, goalKeys, waiting),
                ).length,
              }),
            );
            return {
              id,
              label: taskFilterLabel(t, id),
              options,
              ...(id === "status" && {
                optionsFor: (draft: FilterSelections) => [
                  ...options,
                  ...(draft.status ?? []).flatMap((value) => {
                    const name = recentWaiters.get(value);
                    return name && !waiting.active.has(value)
                      ? [
                          {
                            value,
                            label: t("web.tasks.appearance.waitingFor", {
                              name: `\u2068${name}\u2069`,
                            }),
                            count: 0,
                          },
                        ]
                      : [];
                  }),
                ],
              }),
            };
          })
      : undefined);
  const sortOptions = taskSorts(t);
  const changesAction = !!dataChanges && (
    <div className={css.changesAction}>
      <Button
        variant="secondary"
        size={phone ? "page-action" : "md"}
        onClick={onChanges}
      >
        {t("web.tasks.list.changes", { count: dataChanges })}
      </Button>
    </div>
  );
  const hasRows = tasks.length > 0 || !!served?.filtered;
  const controls = !mapped && hasRows && toolbar && (
    <>
      <div
        data-section-search=""
        className={css.toolbarRow}
        data-phone={phone || undefined}
      >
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
            onAddress({
              ...address,
              filters: served
                ? filters
                : reconcileWaitingFilters(filters, waiting),
            });
          }}
          {...(!served && {
            onApply: ({ filters, sort, grouping }) => {
              const current = reconcileWaitingFilters(filters, waiting);
              const groupBy =
                grouping === "status" ||
                grouping === "agent" ||
                grouping === "goal"
                  ? grouping
                  : address.groupBy;
              if (!board && sort && sameFilters(current, address.filters))
                selectOrder(sort);
              onAddress({
                ...address,
                filters: current,
                sort: sort ?? address.sort,
                groupBy,
              });
            },
            grouping: board
              ? {
                  value: address.groupBy,
                  options: [
                    { value: "status", label: t("web.tasks.list.byStatus") },
                    {
                      value: "agent",
                      label: t("web.tasks.list.filterAgent"),
                    },
                    { value: "goal", label: t("web.tasks.list.filterGoal") },
                  ],
                }
              : undefined,
            sort: address.sort,
            onSortChange: (sort) => {
              selectOrder(sort);
              onAddress({ ...address, sort });
            },
            sortOptions,
            sortControl: board ? (
              <BoardSort
                sort={address.sort}
                sortOptions={sortOptions}
                groupBy={address.groupBy}
                onSort={(sort) => {
                  onAddress({ ...address, sort });
                }}
                onGroupBy={(groupBy) => {
                  onAddress({ ...address, groupBy });
                }}
                phone={false}
              />
            ) : undefined,
            compactFilters: true,
            getResultCount: (filters) => {
              const current = reconcileWaitingFilters(filters, waiting);
              return tasks.filter((task) =>
                matches(task, current, search, goalKeys, waiting),
              ).length;
            },
          })}
        ></ListToolbar>
        {!phone && changesAction}
      </div>
      {strip && groupCounts.length > 0 && (
        <div
          className={css.counts}
          role="group"
          aria-label={t("web.tasks.list.groups")}
        >
          {!board && !sidePanel && (
            <PresetMenu
              phone={phone}
              value={group ? presetHeld : "active"}
              onValue={setPreset}
            />
          )}
          {stripCounts.map(({ key, number }) => (
            <Link
              key={key}
              variant="inline"
              render={<button type="button" />}
              className={css.count}
              aria-pressed={activeGroupShortcut === key}
              onClick={() => {
                setGroup(key);
              }}
            >
              {t.rich("web.tasks.list.groupCount", {
                count: number,
                group: key === "waiting" && allOnReader ? "onYou" : key,
                strong: (chunks) => <strong>{chunks}</strong>,
              })}
            </Link>
          ))}
        </div>
      )}
    </>
  );
  const empty = (
    <div className={css.empty}>
      <PageListState
        title={t("web.tasks.list.empty")}
        line={t("web.tasks.list.emptyLine")}
        actionContent={
          !sidePanel && prompt?.kind === "copy" && !unavailable ? (
            <TaskPromptAction
              prompt={prompt}
              size={size}
              phone={phone}
              primary
            />
          ) : undefined
        }
        action={
          !sidePanel && prompt?.kind === "connect" && !unavailable
            ? { label: t("web.tasks.list.connect"), onClick: prompt.onOpen }
            : undefined
        }
      />
      {sample.length > 0 && (
        <div className={css.sample}>
          <Group title={t("web.tasks.list.sample")}>
            {sample.map((task) => (
              <Row
                key={task.key}
                title={
                  <>
                    {task.title}
                    <VisuallyHidden> {spokenAgent(t, task)}</VisuallyHidden>
                  </>
                }
                leading={<TaskAgent name={task.agent} {...task.agentInfo} />}
                reason={rowReason(t, task)}
                status={localizedStatus(t, task, reader, readerId)}
                age={taskQuietWords(task) ? undefined : task.age}
                tone={taskTone(task)}
              />
            ))}
          </Group>
        </div>
      )}
    </div>
  );
  const viewedResult = (task: Task) =>
    task.id && task.version !== undefined
      ? viewed?.find(
          ({ spaceId, taskId, taskKey, version }) =>
            spaceId === task.spaceId &&
            taskId === task.id &&
            taskKey === task.key &&
            version === task.version,
        )
      : undefined;
  const batch = folded.flatMap((task) => {
    const seen = viewedResult(task);
    return seen &&
      task.group === "review" &&
      task.mayAccept &&
      canOpen(task.key)
      ? [{ ...seen }]
      : [];
  });
  const batchKey = viewStateKey(
    ...batch
      .map(({ spaceId, taskId, taskKey, version }) =>
        viewStateKey(spaceId, taskId, taskKey, version),
      )
      .sort(),
  );
  const canAcceptBatch =
    !unavailable &&
    batch.length === folded.length &&
    new Set(batch.map(({ taskId }) => taskId)).size === batch.length &&
    submittedBatch !== batchKey;
  const [firstFolded, anotherFolded] = folded;
  const foldedGroup = firstFolded && anotherFolded && (
    <TaskFold
      label={t("web.tasks.list.foldedResults", {
        count: folded.length,
        agent: `\u2068${firstFolded.agent}\u2069`,
      })}
      leading={
        <TaskAgent name={firstFolded.agent} {...firstFolded.agentInfo} small />
      }
    >
      <div className={css.foldResults}>
        {folded.map((task) => {
          const states = checked?.[task.key];
          return (
            <Row
              key={task.key}
              leading={
                <TaskAgent name={task.agent} {...task.agentInfo} small />
              }
              title={task.title}
              reason={task.reason}
              status={
                viewedResult(task)
                  ? t("web.tasks.list.viewed")
                  : t("web.tasks.list.viewVersion", {
                      version: task.version ?? 1,
                    })
              }
              onOpen={() => {
                open(task.key);
              }}
              figure={
                states && (
                  <span className={css.foldTested}>
                    <CheckPipsTrack states={states} variant="compact" />
                    <bdi>
                      {t("web.tasks.list.checked", {
                        passed: states.filter((state) => state === "passed")
                          .length,
                        total: states.length,
                      })}
                    </bdi>
                  </span>
                )
              }
            />
          );
        })}
      </div>
      {!unavailable && onAcceptBatch && (
        <div className={css.foldActions}>
          <Button
            size={size}
            variant={selected ? "secondary" : "primary"}
            disabled={!canAcceptBatch}
            onClick={() => {
              if (!canAcceptBatch || acceptedBatches.current.has(batchKey))
                return;
              acceptedBatches.current.add(batchKey);
              setSubmittedBatch(batchKey);
              onAcceptBatch(batch);
            }}
          >
            {t("web.tasks.list.acceptAll")}
          </Button>
        </div>
      )}
    </TaskFold>
  );
  const queryKey = JSON.stringify([
    address.query,
    address.sort,
    address.filters,
  ]);
  const groups = order.map((key) => {
    const loaded = ordered.filter(
      (task) =>
        task.group === key &&
        (!foldedGroup || !foldedResults.includes(task.key)),
    );
    const items = loaded.filter((task) => !nested.has(task));
    // Every loaded row can sit under a parent elsewhere while the group has pages left.
    const first = items[0] ?? (served?.more.has(key) ? loaded[0] : undefined);
    if (!first && !(key === "review" && foldedGroup)) return null;
    const inGroup = served?.counts[key];
    // The group's heading counts the rows under it, not those drawn under a parent elsewhere.
    const total =
      inGroup === undefined
        ? undefined
        : inGroup - [...nested].filter((task) => task.group === key).length;
    const count = Math.max(total ?? 0, items.length);
    const paging = {
      rows: items,
      row,
      phone,
      pageSource: served?.counts,
      queryKey,
      total,
      more: served?.more.has(key),
      loading: served?.loading === key,
      failed: served?.failed === key,
      onNext:
        served &&
        (() => {
          served.onMore(key);
        }),
    };
    const shortcutOpen = group === key;
    const stateSelected = Boolean(
      served && address.filters.status?.includes(key),
    );
    const searchOpen = served ? !!servedSearch : key === "canceled" && !!search;
    const defaultOpen = shortcutOpen || stateSelected || searchOpen;
    if (first && key === "canceled" && !defaultOpen)
      return (
        <TaskFold
          key={key}
          label={t("web.tasks.list.canceledCount", { count })}
          leading={<TaskMark task={first} />}
        >
          <RowGroup>
            <PagedRows {...paging} />
          </RowGroup>
        </TaskFold>
      );
    const unopened = items.filter((task) => task.unopened);
    if (key === "done" && unopened.length > 0) {
      const rest = items.filter((task) => !task.unopened);
      const past = unopened.some((task) => task.pastDone);
      const restCount = Math.max(
        (total ?? 0) - unopened.filter((task) => !task.pastDone).length,
        rest.length,
      );
      return (
        <Group
          key={key}
          title={groupLabel(t, "done")}
          count={past ? undefined : count}
        >
          {unopened.map(row)}
          {restCount > 0 && (
            <TaskFold
              key={defaultOpen ? "open" : "shut"}
              label={
                past
                  ? t("web.tasks.list.moreDone")
                  : t("web.tasks.list.doneCount", { count: restCount })
              }
              defaultOpen={defaultOpen}
            >
              <PagedRows
                {...paging}
                rows={rest}
                total={total === undefined ? undefined : restCount}
              />
            </TaskFold>
          )}
          {served?.moreUnopened && (
            <Link variant="inline" href={served.moreUnopened}>
              {t("web.tasks.list.moreInInbox")}
            </Link>
          )}
        </Group>
      );
    }
    if (first && (key === "planned" || key === "done")) {
      const burst =
        !served && key === "planned" ? items.find((task) => task.burst) : null;
      if (burst) {
        const batch = tasks.filter(
          (task) =>
            task.burst &&
            task.agent === burst.agent &&
            task.goal === burst.goal,
        );
        const toStart = batch.filter((task) => task.group === "planned").length;
        const oneTool = batch.every(
          (task) => task.agentInfo?.harness === burst.agentInfo?.harness,
        );
        return (
          <Group key={key} title={heading(key)} count={count}>
            <RowGroup>
              <TaskFold
                label={t("web.tasks.list.batch", {
                  agent: `\u2068${burst.agent}\u2069`,
                  count: batch.length,
                  target: burst.goalLabel
                    ? `\u2068${burst.goalLabel}\u2069`
                    : t("web.tasks.list.thisSpace"),
                  started: batch.length - toStart,
                  remaining: toStart,
                })}
                leading={
                  <TaskAgent
                    name={burst.agent}
                    {...burst.agentInfo}
                    harness={oneTool ? burst.agentInfo?.harness : undefined}
                  />
                }
              >
                <PagedRows {...paging} />
              </TaskFold>
            </RowGroup>
          </Group>
        );
      }
      return (
        <TaskFold
          key={
            served && defaultOpen
              ? JSON.stringify([key, shortcutOpen, stateSelected, servedSearch])
              : key
          }
          label={t(
            key === "planned"
              ? "web.tasks.list.plannedCount"
              : "web.tasks.list.doneCount",
            { count },
          )}
          leading={<TaskMark task={first} />}
          defaultOpen={defaultOpen}
        >
          <RowGroup>
            <PagedRows {...paging} />
          </RowGroup>
        </TaskFold>
      );
    }
    if (key === "review") {
      const review = foldedGroup ? [...folded, ...items] : items;
      const hasMore =
        (served?.more.has(key) ?? false) ||
        (total !== undefined && total > review.length);
      const foldReview =
        !foldedGroup && (group !== "review" || initialReviewExpanded);
      return (
        <Group
          key={key}
          title={heading(key)}
          count={Math.max(total ?? 0, review.length)}
          headingDetail={oldestWait(review, {
            more: hasMore,
            readerId,
            t,
            format,
          })}
        >
          {foldedGroup}
          {foldedGroup ? (
            items.map(row)
          ) : (
            <PagedRows
              {...paging}
              reviewFold={
                foldReview
                  ? {
                      defaultOpen: initialReviewExpanded,
                      oldestFirst: singleQueueReviews(review, {
                        served: Boolean(served),
                        more: hasMore,
                        reader,
                        readerId,
                      }),
                    }
                  : undefined
              }
            />
          )}
        </Group>
      );
    }
    return (
      <Group key={key} title={heading(key)} count={count}>
        <PagedRows {...paging} />
      </Group>
    );
  });
  const clearRecord = () => {
    onAddress({ ...address, record: undefined });
  };
  const recordFooter = selected && renderRecordFooter?.(selected);
  const record = selected && renderRecord && (
    <RecordPane
      phone={phone}
      compact={phone}
      pinned
      title={<RecordTitle task={selected} />}
      actions={
        <>
          <small>
            <LtrValue>{selected.key}</LtrValue>
          </small>
          {!unavailable && renderRecordActions?.(selected)}
        </>
      }
      footer={
        recordFooter && (
          <div className={css.recordActions} data-phone={phone || undefined}>
            {recordFooter}
          </div>
        )
      }
      onClose={close}
      returnFocus={origin}
    >
      {renderRecord(selected, clearRecord)}
    </RecordPane>
  );
  const list = (
    <NamedOrderMotion
      list={orderList}
      intent={orderIntent}
      order={address.sort}
      query={address.query}
      filters={address.filters}
      rowSelector="[data-space-list-row]"
    >
      <div ref={orderList} className={css.groups}>
        {groups}
      </div>
    </NamedOrderMotion>
  );
  const layout =
    state === "error" ? (
      <PageListState
        title={t("web.tasks.list.failed")}
        line={t("web.tasks.list.tryLater")}
        action={{ label: t("web.tasks.list.retry"), onClick: onRetry }}
        pose="error"
      />
    ) : mapped ? (
      <GoalMapView map={map} phone={phone} />
    ) : !tasks.length && !served?.filtered ? (
      empty
    ) : !ordered.length ? (
      <div ref={noMatches}>
        <NoListMatches
          message={t("web.tasks.list.noMatch")}
          onClear={() => {
            if (noMatches.current?.contains(document.activeElement))
              page.current?.focus({ preventScroll: true });
            onAddress({ ...address, filters: {}, query: "" });
          }}
        />
      </div>
    ) : board ? (
      <TasksBoardView
        namespace={props.namespace}
        webBase={webBase}
        navigation={navigation}
        spaceId={props.spaceId}
        spaceSlug={props.spaceSlug}
        phone={phone}
        tasks={ordered}
        spaceTasks={tasks}
        agentNames={props.agentNames}
        goals={goals}
        groupBy={address.groupBy}
        selected={selected?.key}
        unseen={unseen}
        currentReader={reader}
        currentReaderId={readerId}
        dragEnabled={!!canUseVerdicts && !unavailable}
        preview={previewDrag}
        initiallyFolded={initiallyFolded}
        folds={props.folds}
        settled={settled}
        record={record}
        onOpen={open}
        onFolds={props.onFolds}
        onCanceled={() => {
          onAddress({
            ...address,
            mode: "list",
            filters: { group: ["canceled"] },
          });
        }}
        onDecision={props.onDecision}
      />
    ) : sidePanel ? (
      list
    ) : (
      <RecordLayout list={list}>{record}</RecordLayout>
    );

  return (
    <section {...surface} ref={page} tabIndex={-1} aria-label={title}>
      {blockedReason && state !== "offline" && readOnlyNotice && (
        <div className={css.readOnlyBanner}>{readOnlyNotice}</div>
      )}
      {!sidePanel && (
        <TaskPromptAction
          prompt={!phone && hasRows && !mapped ? prompt : undefined}
          phone={phone}
          primary={false}
          hidden={unavailable}
          render={(action, fallback) => (
            <>
              <Header
                title={title}
                detail={phone && changesAction}
                reflowTitle
                actions={
                  <>
                    {state !== "error" &&
                      (tasks.length > 0 || mapAvailable) &&
                      (boardReleased || mapAvailable) && (
                        <TasksViewSwitch
                          phone={phone}
                          mode={viewMode}
                          board={boardReleased}
                          map={mapAvailable}
                          onMode={(mode) => {
                            const scroller =
                              page.current && scrollContainer(page.current);
                            positions.current.set(
                              viewMode,
                              scroller?.scrollTop ?? 0,
                            );
                            restore.current = { from: viewMode, to: mode };
                            onAddress({ ...address, mode });
                          }}
                        />
                      )}
                    {action}
                  </>
                }
              />
              {fallback}
            </>
          )}
        />
      )}
      {!sidePanel && state !== "error" && spaceBanner}
      {state === "offline" ? (
        <OfflineNotice onRetry={onRetry} />
      ) : (
        !sidePanel && <FrameOfflineNotice />
      )}
      {blockedReason && state !== "offline" && !readOnlyNotice && (
        <CapabilityLine cause="read-only" className={css.readOnlyLine}>
          {blockedReason}
        </CapabilityLine>
      )}
      {receipt && (
        <Notice role="status" tone="success">
          {receipt}
        </Notice>
      )}
      {controls}
      {layout}
      {!sidePanel &&
        phone &&
        hasRows &&
        !selected &&
        !workspaceDock &&
        availablePrompt && (
          <Dock>
            <TaskPromptAction prompt={availablePrompt} phone primary />
          </Dock>
        )}
      {!sidePanel && connect}
    </section>
  );
}
