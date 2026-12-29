"use client";

import { agentName } from "../../agent-name";
import { useLocale, useTranslations } from "#translator";
import type { FilterField, FilterOption } from "@lorebay/ui/filter-bar";
import type { Translate } from "@lorebay/ui/messages";
import { useParams, useRouter } from "next/navigation";
import {
  startTransition,
  useOptimistic,
  useRef,
  useState,
  type ReactNode,
} from "react";

import {
  listTasks,
  taskGroupNames,
  taskStates,
  type TaskSummary,
} from "../../api/tasks";
import {
  allowedRouteHref,
  basedRouteHref,
  connectToolAddress,
  sceneRouteHref,
  type SceneNavigation,
} from "../../shell/route-navigation";
import { useAppRefresh } from "../../shell/navigation";
import { MAX_LIST_PAGE } from "../../web-settings";
import { peopleFind } from "../../views/spaces/tasks/tasks-list/people-find";
import { taskStatusLabel } from "../../views/spaces/tasks/tasks-list/task-appearance";
import {
  displayGroupOrder,
  type TaskDisplayGroup,
  type TaskGroup,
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

type ApiGroup = (typeof taskGroupNames)[number];

type Paging = {
  kind: "loading" | "failed" | "offline";
  sourceGroup: ApiGroup;
  displayGroup: TaskDisplayGroup;
};

type TaskWindow = {
  source: { answer: TasksAnswer };
  rows: TaskSummary[];
  /** Independent cursor per server source group so merges never hide later pages. */
  sourceCursors: Partial<Record<ApiGroup, string | null>>;
  counts: Partial<Record<TaskGroup, number>>;
  now: number;
  paging?: Paging;
};

function initialWindow(first: TasksAnswer, now: number): TaskWindow {
  const counts: TaskWindow["counts"] = {};
  const sourceCursors: TaskWindow["sourceCursors"] = {};
  for (const { group, count, next_cursor } of first.groups ?? []) {
    counts[viewGroup(group)] = count;
    sourceCursors[group] = next_cursor;
  }
  return {
    source: { answer: first },
    rows: first.items,
    counts,
    sourceCursors,
    now,
  };
}

function sourceGroupsForDisplay(display: TaskDisplayGroup): ApiGroup[] {
  switch (display) {
    case "waiting_on_you":
      return ["waiting_on_people", "to_review"];
    case "needs_a_look":
      return ["failed_or_quiet", "returned", "waiting_on_people", "to_review"];
    case "working":
      return ["working"];
    case "planned":
      return ["planned"];
    case "done":
      return ["done", "canceled"];
  }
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
    sort: "longest_wait",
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
  return tasksQuery({
    q: next.query,
    agent: agent?.at(-1),
    person: sponsor?.at(-1),
    goal: goal?.at(-1),
    state: status?.at(-1),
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
  readerId?: string,
): FilterField[] {
  const agents = new Map<
    string,
    { name: string; sponsor?: { id: string; name: string } }
  >();
  for (const {
    agent_id: id,
    agent_name: name,
    agent_sponsor: sponsor,
  } of rows) {
    if (id && name) agents.set(id, { name, sponsor });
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

const keywordLimit = 200;
const keywordCharacter = /\P{White_Space}/u;
const isolate = (text: string) => `\u2068${text}\u2069`;
const noop = () => {};

export function TasksClient({
  scene,
  webBase,
  reader,
  readerId,
  query,
  first,
  initialError = false,
  waitingOverflow = false,
  urlViewOverride,
  readAt,
  unopened,
  moreUnopened,
  chosenPerson,
  canConnect,
  readOnly,
  spaceBanner,
}: {
  scene: SceneNavigation;
  webBase: string;
  reader: string;
  readerId?: string;
  query: TasksQuery;
  first: TasksAnswer;
  initialError?: boolean;
  waitingOverflow?: boolean;
  urlViewOverride?: "list" | "board" | "map";
  readAt: number;
  unopened: readonly TaskSummary[];
  moreUnopened: boolean;
  chosenPerson?: FilterOption;
  canConnect: boolean;
  readOnly: boolean;
  spaceBanner?: ReactNode;
}) {
  const locale = useLocale();
  const t = useTranslations();
  const router = useRouter();
  const refresh = useAppRefresh();
  const { key: openTask } = useParams<{ key?: string }>();
  const phone = usePhone();
  const [optimistic, showQuery] = useOptimistic(query);
  const [known] = useState(() => new Map<string, FilterOption>());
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
  const [stored, setWindow] = useState(() => initialWindow(first, readAt));
  const pending = useRef<TaskWindow["source"] | undefined>(undefined);
  const current =
    stored.source.answer === first ? stored : initialWindow(first, readAt);
  if (current !== stored) setWindow(current);
  const chosen = optimistic.person
    ? ((optimistic.person === query.person ? chosenPerson : undefined) ??
      known.get(optimistic.person) ??
      chosenPerson)
    : undefined;
  const address = {
    ...listAddress({ ...optimistic, person: chosen?.value }),
    query: searchDraft.value,
    record: openTask,
  };

  function onAddress(next: TasksListAddress) {
    const draft =
      next.query === searchDraft.value
        ? next.query
        : Array.from(next.query.replaceAll("\0", ""))
            .slice(0, keywordLimit)
            .join("");
    if (draft !== searchDraft.value)
      setSearchDraft({ ...searchDraft, value: draft });
    const keyword = keywordCharacter.test(draft) ? draft : "";
    const updated = queryFromAddress({ ...next, query: keyword });
    const search = searchParams(updated).toString();
    if (search === searchParams(optimistic).toString()) return;
    const href = sceneRouteHref(webBase, scene, "tasks");
    if (!href) return;
    const url = new URL(href);
    url.search = search;
    startTransition(() => {
      showQuery(updated);
      router.replace(url.href, { scroll: false });
    });
  }

  async function fetchMoreSource(
    apiGroup: ApiGroup,
    displayGroup: TaskDisplayGroup,
  ) {
    const cursor = current.sourceCursors[apiGroup];
    const { source } = current;
    if (!cursor || pending.current === source) return;
    pending.current = source;
    setWindow({
      ...current,
      paging: { kind: "loading", sourceGroup: apiGroup, displayGroup },
    });
    const url = new URL(webBase.replace(/\/+$/u, "") + "/web/tasks");
    const search = searchParams(query);
    search.set("namespace", scene.navigation.namespaceId ?? scene.namespace);
    search.set("space", scene.spaceId);
    search.set("group", apiGroup);
    search.set("cursor", cursor);
    if (apiGroup === "waiting_on_people" || apiGroup === "to_review") {
      search.set("limit", String(MAX_LIST_PAGE));
    }
    url.search = search.toString();
    try {
      const response = await fetch(url);
      if (!response.ok) throw new Error("Couldn’t load more tasks.");
      const page = listTasks.answer.parse(await response.json());
      const now = Date.now();
      setWindow((value) => {
        if (value.source !== source) return value;
        const ids = new Set(value.rows.map(({ task_id }) => task_id));
        return {
          ...value,
          rows: [
            ...value.rows,
            ...page.items.filter(({ task_id }) => !ids.has(task_id)),
          ],
          sourceCursors: {
            ...value.sourceCursors,
            [apiGroup]: page.next_cursor,
          },
          now,
          paging: undefined,
        };
      });
    } catch {
      const kind = navigator.onLine ? "failed" : "offline";
      setWindow((value) =>
        value.source === source
          ? {
              ...value,
              paging: { kind, sourceGroup: apiGroup, displayGroup },
            }
          : value,
      );
    } finally {
      if (pending.current === source) pending.current = undefined;
    }
  }

  function onMoreDisplay(displayGroup: TaskDisplayGroup) {
    const nextSource = sourceGroupsForDisplay(displayGroup).find((source) =>
      Boolean(current.sourceCursors[source]),
    );
    if (nextSource) void fetchMoreSource(nextSource, displayGroup);
  }

  function onOpen(key: string) {
    const href = sceneRouteHref(webBase, scene, "task", key);
    if (!href || key === openTask) return;
    router.push(href);
  }

  const { paging, sourceCursors, counts, rows, now } = current;
  const moreByDisplay = new Set<TaskDisplayGroup>(
    displayGroupOrder.filter((display) =>
      sourceGroupsForDisplay(display).some((source) =>
        Boolean(sourceCursors[source]),
      ),
    ),
  );
  const stillWaitingOverflow =
    waitingOverflow &&
    Boolean(sourceCursors.waiting_on_people || sourceCursors.to_review);
  const state = initialError
    ? "error"
    : paging?.kind === "offline"
      ? "offline"
      : "ready";
  const personField: FilterField = {
    id: "sponsor",
    label: taskFilterLabel(t, "sponsor"),
    single: true,
    options: chosen ? [chosen] : [],
    find: peopleFind(findSpacePeople(webBase, scene, chosen?.value, known)),
  };
  const filtered = searchParams(query).size > 0;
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
          soleAgentName: serverPrompt.agent?.name,
          label: serverPrompt.agent
            ? t.markup("web.tasks.copyPromptFor", {
                agent: serverPrompt.agent.name,
                v: isolate,
              })
            : t("web.tasks.copyPrompt"),
          text: serverPrompt.text,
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
      tasks={tasks}
      urlViewOverride={urlViewOverride}
      served={{
        counts,
        waitingOverflow: stillWaitingOverflow,
        moreUnopened: inbox || undefined,
        more: new Set(
          taskGroupNames
            .filter((group) => Boolean(sourceCursors[group]))
            .map(viewGroup),
        ),
        moreByDisplay,
        loadingDisplay:
          paging?.kind === "loading" ? paging.displayGroup : undefined,
        failedDisplay:
          paging?.kind === "failed" ? paging.displayGroup : undefined,
        onMoreDisplay,
        filtered,
        loading:
          paging?.kind === "loading"
            ? viewGroup(paging.sourceGroup)
            : undefined,
        failed:
          paging?.kind === "failed" ? viewGroup(paging.sourceGroup) : undefined,
        onMore: (group) => {
          const apiGroup = taskGroupNames.find(
            (value) => viewGroup(value) === group,
          );
          if (apiGroup) {
            const target: TaskDisplayGroup =
              apiGroup === "waiting_on_people" || apiGroup === "to_review"
                ? "waiting_on_you"
                : apiGroup === "failed_or_quiet" || apiGroup === "returned"
                  ? "needs_a_look"
                  : apiGroup === "planned"
                    ? "planned"
                    : apiGroup === "working"
                      ? "working"
                      : "done";
            void fetchMoreSource(apiGroup, target);
          }
        },
      }}
      filterFields={taskFilters(t, rows, personField, optimistic, readerId)}
      address={address}
      onAddress={onAddress}
      onOpen={onOpen}
      onRetry={refresh}
    />
  );
}
