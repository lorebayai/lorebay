"use client";

import { useLocale, useTranslations } from "#translator";
import type { FilterField, FilterOption } from "@lorebay/ui/filter-bar";
import type { Translate } from "@lorebay/ui/messages";
import { useRouter } from "next/navigation";
import {
  startTransition,
  useOptimistic,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { agentName } from "../../agent-name";
import {
  listTasks,
  taskGroupNames,
  taskStates,
  type TaskSummary,
  type WebTaskSummary,
} from "../../api/tasks";
import { useAppRefresh } from "../../shell/navigation";
import {
  allowedRouteHref,
  basedRouteHref,
  connectToolAddress,
  sceneRouteHref,
  type SceneNavigation,
} from "../../shell/route-navigation";
import { peopleFind } from "../../views/spaces/tasks/tasks-list/people-find";
import { taskStatusLabel } from "../../views/spaces/tasks/tasks-list/task-appearance";
import type {
  TaskDisplayGroup,
  TaskGroup,
} from "../../views/spaces/tasks/tasks-list/tasks-list-model";
import {
  TasksListView,
  taskFilterLabel,
  type TasksListAddress,
} from "../../views/spaces/tasks/tasks-list/tasks-list-view";
import {
  taskRow,
  tasksQuery,
  viewGroup,
  type TasksAnswer,
  type TasksQuery,
} from "./tasks-data";
import { findSpacePeople } from "./tasks-people";
import { usePhone } from "./use-phone";

const keywordLimit = 200;
const keywordCharacter = /\P{White_Space}/u;

type Paging = {
  kind: "loading" | "failed" | "offline";
  group: TaskDisplayGroup;
};

type TaskWindow = {
  source: { answer: TasksAnswer };
  rows: WebTaskSummary[];
  cursors: Partial<Record<TaskDisplayGroup, string | null>>;
  displayCounts: Partial<Record<TaskDisplayGroup, number>>;
  counts: Partial<Record<TaskGroup, number>>;
  hasFailed: boolean;
  now: number;
  paging?: Paging;
};

function initialWindow(first: TasksAnswer, now: number): TaskWindow {
  const counts: TaskWindow["counts"] = {};
  const displayCounts: TaskWindow["displayCounts"] = {};
  const cursors: TaskWindow["cursors"] = {};
  let hasFailed = false;
  for (const { group, count, next_cursor, has_failed } of first.groups ?? []) {
    displayCounts[group] = count;
    counts[viewGroup(group)] = count;
    cursors[group] = next_cursor;
    if (group === "needs_a_look" && has_failed) hasFailed = true;
  }
  return {
    source: { answer: first },
    rows: first.items,
    counts,
    displayCounts,
    cursors,
    hasFailed,
    now,
  };
}

function searchParams({
  q,
  agent,
  person,
  goal,
  state,
  own,
  group,
}: TasksQuery) {
  const params = new URLSearchParams();
  for (const [name, value] of Object.entries({
    q,
    agent,
    person,
    goal,
    state,
    own: own ? "1" : undefined,
    group,
  })) {
    if (value) params.set(name, value);
  }
  return params;
}

function listAddress(query: TasksQuery): TasksListAddress {
  const selected = (value: string | undefined) => (value ? [value] : []);
  return {
    mode: "list",
    groupBy: "status",
    sort: "priority",
    query: query.q ?? "",
    filters: {
      agent: selected(query.agent),
      sponsor: selected(query.person),
      goal: selected(query.goal),
      status: selected(query.state),
      mine: selected(query.own ? "1" : undefined),
      group: selected(query.group && viewGroup(query.group)),
    },
  };
}

function queryFromAddress(next: TasksListAddress) {
  const { agent, sponsor, goal, status, mine, group } = next.filters;
  const person = sponsor?.at(-1);
  const state = status?.at(-1);
  return tasksQuery({
    q: next.query,
    agent: agent?.at(-1),
    person,
    goal: goal?.at(-1),
    state,
    own: mine?.includes("1") ? "1" : undefined,
    group: taskGroupNames.find((key) => viewGroup(key) === group?.at(-1)),
  });
}

function withChosen(
  options: readonly FilterOption[],
  chosen: string | undefined,
) {
  return chosen && !options.some(({ value }) => value === chosen)
    ? [...options, { value: chosen }]
    : options;
}

function taskFilters(
  t: Translate,
  rows: readonly TaskSummary[],
  person: FilterField,
  query: TasksQuery,
  chosenGoal?: FilterOption,
  readerId?: string,
): FilterField[] {
  const agents = new Map<
    string,
    { name: string; sponsor?: { id: string; name: string } }
  >();
  const goals = new Map<string, string>();
  const keyToId = new Map<string, string>();
  for (const {
    agent_id: id,
    agent_name: name,
    agent_sponsor: sponsor,
    goal,
  } of rows) {
    if (id && name) agents.set(id, { name, sponsor });
    if (goal) {
      goals.set(goal.id, goal.title);
      keyToId.set(goal.key, goal.id);
    }
  }
  const resolvedGoal = query.goal
    ? (chosenGoal?.value ?? keyToId.get(query.goal) ?? query.goal)
    : undefined;
  if (chosenGoal && !goals.has(chosenGoal.value) && chosenGoal.label) {
    goals.set(chosenGoal.value, chosenGoal.label);
  }
  return [
    {
      id: "agent",
      label: taskFilterLabel(t, "agent"),
      single: true,
      options: withChosen(
        Array.from(agents, ([value, { name, sponsor }]) => ({
          value,
          label: agentName(t, name, sponsor, readerId),
        })),
        query.agent,
      ),
    },
    person,
    ...(goals.size > 0 || resolvedGoal
      ? [
          {
            id: "goal",
            label: taskFilterLabel(t, "goal"),
            single: true,
            options: withChosen(
              Array.from(goals, ([value, label]) => ({ value, label })),
              resolvedGoal,
            ),
          },
        ]
      : []),
    {
      id: "status",
      label: taskFilterLabel(t, "status"),
      single: true,
      options: taskStates.map((value) => ({
        value,
        label: taskStatusLabel(t, value),
      })),
    },
    {
      id: "mine",
      label: t("web.tasks.listFilters.mine"),
      single: true,
      options: [
        { value: "1", label: t("web.tasks.listFilters.workingOrWaiting") },
      ],
    },
  ];
}

const noop = () => undefined;

export function TasksClient({
  scene,
  webBase,
  spaceBanner,
  reader,
  readerId,
  query,
  urlViewOverride,
  first,
  readAt,
  unopened,
  moreUnopened,
  chosenPerson,
  chosenGoal,
  canConnect,
  readOnly,
}: {
  scene: SceneNavigation;
  webBase: string;
  spaceBanner?: ReactNode;
  reader: string;
  readerId?: string;
  query: TasksQuery;
  urlViewOverride?: "list" | "board" | "map";
  first: TasksAnswer;
  readAt: number;
  /** Finished tasks whose result the reader hasn't opened, newest first. */
  unopened: readonly WebTaskSummary[];
  moreUnopened: boolean;
  chosenPerson?: FilterOption;
  chosenGoal?: FilterOption;
  canConnect: boolean;
  readOnly: boolean;
}) {
  const router = useRouter();
  const refresh = useAppRefresh();
  const t = useTranslations();
  const locale = useLocale();
  const phone = usePhone();
  const [known] = useState(() => new Map<string, FilterOption>());
  const chosen =
    chosenPerson ?? (query.person ? known.get(query.person) : undefined);
  if (chosen && query.person) known.set(query.person, chosen);
  const [optimistic, showQuery] = useOptimistic(query);
  const [searchDraft, setSearchDraft] = useState({
    source: optimistic.q,
    value: optimistic.q ?? "",
  });
  if (searchDraft.source !== optimistic.q) {
    setSearchDraft({
      source: optimistic.q,
      value:
        optimistic.q ??
        (keywordCharacter.test(searchDraft.value) ? "" : searchDraft.value),
    });
  }
  const address: TasksListAddress = {
    ...listAddress({
      ...optimistic,
      person:
        optimistic.person === query.person
          ? (chosen?.value ?? optimistic.person)
          : optimistic.person,
      goal:
        optimistic.goal === query.goal
          ? (chosenGoal?.value ?? optimistic.goal)
          : optimistic.goal,
    }),
    query: searchDraft.value,
  };
  const [stored, setWindow] = useState(() => initialWindow(first, readAt));
  const current =
    stored.source.answer === first ? stored : initialWindow(first, readAt);
  if (current !== stored) setWindow(current);
  const pending = useRef<TaskWindow["source"] | undefined>(undefined);

  function pushQuery(
    updated: TasksQuery,
    options?: { clearUrlView?: boolean },
  ) {
    const params = searchParams(updated);
    if (urlViewOverride && !options?.clearUrlView) {
      params.set("view", urlViewOverride);
    }
    const currentParams = searchParams(optimistic);
    if (urlViewOverride) currentParams.set("view", urlViewOverride);
    if (params.toString() === currentParams.toString()) return;
    const path = sceneRouteHref(webBase, scene, "tasks");
    if (!path) return;
    startTransition(() => {
      showQuery(updated);
      router.replace(params.size ? `${path}?${params.toString()}` : path, {
        scroll: false,
      });
    });
  }

  function onAddress(
    next: TasksListAddress,
    options?: { clearUrlView?: boolean },
  ) {
    const draft =
      next.query === searchDraft.value
        ? next.query
        : Array.from(next.query.replaceAll("\0", ""))
            .slice(0, keywordLimit)
            .join("");
    if (draft !== searchDraft.value) {
      setSearchDraft({ ...searchDraft, value: draft });
    }
    const keyword = keywordCharacter.test(draft) ? draft : "";
    const target = queryFromAddress({ ...next, query: keyword });
    pushQuery(target, options);
  }

  async function onMoreDisplay(group: TaskDisplayGroup) {
    const cursor = current.cursors[group];
    const { source } = current;
    if (!cursor || pending.current === source) return;
    pending.current = source;
    setWindow({ ...current, paging: { kind: "loading", group } });
    const url = new URL(webBase.replace(/\/+$/u, "") + "/web/tasks");
    const search = searchParams({
      ...query,
      person: chosen?.value ?? query.person,
    });
    search.set("namespace", scene.navigation.namespaceId ?? scene.namespace);
    search.set("space", scene.spaceId);
    search.set("group", group);
    search.set("cursor", cursor);
    url.search = search.toString();
    try {
      const response = await fetch(url);
      if (!response.ok) throw new Error(t("web.tasks.list.failedMore"));
      const page = listTasks.answer.parse(await response.json());
      const now = Date.now();
      setWindow((value) => {
        if (value.source !== source) return value;
        const ids = new Set(value.rows.map(({ task_id }) => task_id));
        const nextCounts = { ...value.counts };
        const nextDisplayCounts = { ...value.displayCounts };
        let nextHasFailed = value.hasFailed;
        for (const entry of page.groups ?? []) {
          nextDisplayCounts[entry.group] = entry.count;
          nextCounts[viewGroup(entry.group)] = entry.count;
          if (
            entry.group === "needs_a_look" &&
            entry.has_failed !== undefined
          ) {
            nextHasFailed = entry.has_failed;
          }
        }
        return {
          ...value,
          rows: [
            ...value.rows,
            ...page.items.filter(({ task_id }) => !ids.has(task_id)),
          ],
          cursors: { ...value.cursors, [group]: page.next_cursor },
          counts: nextCounts,
          displayCounts: nextDisplayCounts,
          hasFailed: nextHasFailed,
          now,
          paging: undefined,
        };
      });
    } catch {
      const offline = typeof navigator !== "undefined" && !navigator.onLine;
      setWindow((value) =>
        value.source === source
          ? {
              ...value,
              paging: { kind: offline ? "offline" : "failed", group },
            }
          : value,
      );
    } finally {
      if (pending.current === source) pending.current = undefined;
    }
  }

  function onOpen(key: string) {
    const href = sceneRouteHref(webBase, scene, "task", key);
    if (!href) return;
    router.push(href);
  }

  const { paging, cursors, counts, displayCounts, hasFailed, rows, now } =
    current;
  const loadingDisplay = paging?.kind === "loading" ? paging.group : undefined;
  const failedDisplay = paging?.kind === "failed" ? paging.group : undefined;
  const state = paging?.kind === "offline" ? "offline" : "ready";
  const personField: FilterField = {
    id: "sponsor",
    label: taskFilterLabel(t, "sponsor"),
    single: true,
    options: chosen ? [chosen] : [],
    find: peopleFind(findSpacePeople(webBase, scene, chosen?.value, known)),
  };
  const filtered = Boolean(
    query.q ||
    query.agent ||
    query.person ||
    query.goal ||
    query.state ||
    query.own ||
    query.group,
  );
  const fresh = new Set(unopened.map(({ task_id }) => task_id));
  const tasks = [
    ...unopened.map((summary) => ({
      ...taskRow(locale, summary, scene.spaceId, now, t, readerId),
      unopened: true,
      pastDone: summary.group === null,
    })),
    ...rows
      .filter(({ task_id }) => !fresh.has(task_id))
      .map((summary) =>
        taskRow(locale, summary, scene.spaceId, now, t, readerId),
      ),
  ];
  const inboxBase = moreUnopened && basedRouteHref(webBase, "inbox");
  const inbox = inboxBase
    ? allowedRouteHref(
        webBase,
        scene.navigation,
        `${inboxBase}?namespace=${encodeURIComponent(scene.namespace)}`,
        "inbox",
      )
    : undefined;
  const agents = canConnect
    ? allowedRouteHref(
        webBase,
        scene.navigation,
        basedRouteHref(webBase, "my_agents"),
        "my_agents",
      )
    : undefined;
  const serverPrompt = first.prompt;
  const prompt =
    !readOnly && serverPrompt?.kind === "copy"
      ? {
          kind: "copy" as const,
          label: serverPrompt.label,
          text: serverPrompt.text,
          soleAgentName: serverPrompt.agent?.name,
        }
      : serverPrompt?.kind === "connect" && agents
        ? {
            kind: "connect" as const,
            onOpen: () => {
              router.push(
                connectToolAddress(agents, scene.namespace, scene.spaceId),
              );
            },
          }
        : undefined;

  return (
    <TasksListView
      {...scene}
      webBase={webBase}
      spaceBanner={spaceBanner}
      readOnly={readOnly}
      phone={phone}
      presentation="page"
      state={state}
      reader={reader}
      readerId={readerId}
      agentNames={[]}
      folds={{}}
      onFolds={noop}
      onDecision={noop}
      prompt={prompt}
      urlViewOverride={urlViewOverride}
      tasks={tasks}
      served={{
        counts,
        displayCounts,
        hasFailed,
        moreUnopened: inbox || undefined,
        more: new Set(
          taskGroupNames
            .map(viewGroup)
            .filter(
              (group) =>
                taskGroupNames.some(
                  (api) => viewGroup(api) === group && cursors[api],
                ) &&
                (!loadingDisplay || viewGroup(loadingDisplay) === group),
            ),
        ),
        moreByDisplay: new Set(
          taskGroupNames.filter(
            (group) =>
              cursors[group] && (!loadingDisplay || loadingDisplay === group),
          ),
        ),
        filtered,
        loading: loadingDisplay && viewGroup(loadingDisplay),
        loadingDisplay,
        failed: failedDisplay && viewGroup(failedDisplay),
        failedDisplay,
        onMore: (group) => {
          const api = taskGroupNames.find((key) => viewGroup(key) === group);
          if (api) void onMoreDisplay(api);
        },
        onMoreDisplay: (group) => {
          void onMoreDisplay(group);
        },
      }}
      filterFields={taskFilters(
        t,
        rows,
        personField,
        optimistic,
        chosenGoal,
        readerId,
      )}
      address={address}
      onAddress={onAddress}
      onOpen={onOpen}
      onRetry={refresh}
    />
  );
}
