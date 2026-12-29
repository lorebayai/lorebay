"use client";

import { agentName } from "../../agent-name";
import { useLocale, useTranslations } from "#translator";
import type { FilterField, FilterOption } from "@lorebay/ui/filter-bar";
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
  type WebTaskSummary,
} from "../../api/tasks";
import {
  allowedRouteHref,
  basedRouteHref,
  connectToolAddress,
  sceneRouteHref,
  type SceneNavigation,
} from "../../shell/route-navigation";
import { useAppRefresh } from "../../shell/navigation";
import { useSpacePanelKept } from "../layouts/space-panel";
import { peopleFind } from "../../views/spaces/tasks/tasks-list/people-find";
import type { Translate } from "@lorebay/ui/messages";
import { taskStatusLabel } from "../../views/spaces/tasks/tasks-list/task-appearance";
import { PromptCopyAction } from "../../views/spaces/prompt-copy-action";
import type { TaskGroup } from "../../views/spaces/tasks/tasks-list/tasks-list-model";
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
import { useTaskSponsorQuestion } from "./task-sponsor-question";
import { usePhone } from "./use-phone";

type Paging = { kind: "loading" | "failed" | "offline"; group: TaskGroup };
type TaskWindow = {
  source: { answer: TasksAnswer };
  rows: WebTaskSummary[];
  cursors: Partial<Record<TaskGroup, string | null>>;
  counts: Partial<Record<TaskGroup, number>>;
  now: number;
  paging?: Paging;
};

function initialWindow(first: TasksAnswer, now: number): TaskWindow {
  const counts: TaskWindow["counts"] = {};
  const cursors: TaskWindow["cursors"] = {};
  for (const { group, count, next_cursor } of first.groups ?? []) {
    counts[viewGroup(group)] = count;
    cursors[viewGroup(group)] = next_cursor;
  }
  return {
    source: { answer: first },
    rows: first.items,
    counts,
    cursors,
    now,
  };
}

function searchParams({ q, agent, person, state, own, group }: TasksQuery) {
  const params = new URLSearchParams();
  for (const [name, value] of Object.entries({
    q,
    agent,
    person,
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
  const preset =
    query.state === "canceled" && query.group === "done"
      ? "canceled"
      : query.group && viewGroup(query.group);
  return {
    mode: "list",
    groupBy: "status",
    sort: "priority",
    query: query.q ?? "",
    filters: {
      agent: selected(query.agent),
      sponsor: selected(query.person),
      status: selected(query.state),
      mine: selected(query.own ? "1" : undefined),
      group: selected(preset),
    },
  };
}

function queryFromAddress(next: TasksListAddress, previous: TasksQuery) {
  const { agent, sponsor, status, mine, group } = next.filters;
  const person = sponsor?.at(-1);
  const state = status?.at(-1);
  const chosenGroup = group?.at(-1);
  const isCanceled = chosenGroup === "canceled";
  const clearedCanceled =
    previous.group === "done" &&
    previous.state === "canceled" &&
    !isCanceled &&
    state === "canceled";
  return tasksQuery({
    q: next.query,
    agent: agent?.at(-1),
    person,
    state: isCanceled ? "canceled" : clearedCanceled ? undefined : state,
    own: mine?.includes("1") ? "1" : undefined,
    group: isCanceled
      ? "done"
      : taskGroupNames.find((key) => viewGroup(key) === chosenGroup),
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
  readAt: number;
  /** Finished tasks whose result the reader hasn't opened, newest first. */
  unopened: readonly WebTaskSummary[];
  moreUnopened: boolean;
  /** The person the address filters by, as the page read it. */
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
  const { keptRecord, clearKeptRecord, panelOpen } = useSpacePanelKept();
  const [optimistic, showQuery] = useOptimistic(query);
  // A new choice shows its name before the page answers.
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
  // The page's answer wins; a choice it has yet to answer is named from what was loaded.
  const chosen = optimistic.person
    ? ((optimistic.person === query.person ? chosenPerson : undefined) ??
      known.get(optimistic.person) ??
      chosenPerson)
    : undefined;
  const address = {
    // The page names an old address's person by ID, which the filter ticks.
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
    const updated = queryFromAddress({ ...next, query: keyword }, optimistic);
    const search = searchParams(updated).toString();
    if (search === searchParams(optimistic).toString()) return;
    clearKeptRecord();
    const href = sceneRouteHref(webBase, scene, "tasks");
    if (!href) return;
    const url = new URL(href);
    url.search = search;
    startTransition(() => {
      showQuery(updated);
      router.replace(url.href, { scroll: false });
    });
  }

  async function onMore(group: TaskGroup) {
    const cursor = current.cursors[group];
    const apiGroup = taskGroupNames.find((value) => viewGroup(value) === group);
    const { source } = current;
    if (!cursor || !apiGroup || pending.current === source) return;
    pending.current = source;
    setWindow({ ...current, paging: { kind: "loading", group } });
    const url = new URL(webBase.replace(/\/+$/u, "") + "/web/tasks");
    const search = searchParams({
      ...query,
      person: chosen?.value ?? query.person,
    });
    search.set("namespace", scene.navigation.namespaceId ?? scene.namespace);
    search.set("space", scene.spaceId);
    search.set("group", apiGroup);
    search.set("cursor", cursor);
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
          cursors: { ...value.cursors, [group]: page.next_cursor },
          now,
          paging: undefined,
        };
      });
    } catch {
      const kind = navigator.onLine ? "failed" : "offline";
      setWindow((value) =>
        value.source === source ? { ...value, paging: { kind, group } } : value,
      );
    } finally {
      if (pending.current === source) pending.current = undefined;
    }
  }

  function onOpen(key: string) {
    const href = sceneRouteHref(webBase, scene, "task", key);
    if (!href || key === openTask) return;
    clearKeptRecord();
    if (panelOpen) router.replace(href, { scroll: false });
    else router.push(href, { scroll: false });
  }

  const { paging, cursors, counts, rows, now } = current;
  const loading = paging?.kind === "loading" ? paging.group : undefined;
  const state = paging?.kind === "offline" ? "offline" : "ready";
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
  const summaries = new Map(
    [...rows, ...unopened].map((task) => [task.task_id, task]),
  );
  const actingReader = canConnect && !readOnly ? readerId : undefined;
  const sponsorQuestion = useTaskSponsorQuestion(
    phone,
    {
      namespace: scene.navigation.namespaceId ?? scene.namespace,
      space: scene.spaceId,
    },
    actingReader,
    (id) => summaries.get(id),
    first,
  );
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
  const list = (
    <TasksListView
      {...scene}
      webBase={webBase}
      spaceBanner={spaceBanner}
      receipt={sponsorQuestion.receipt}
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
      renderRowControls={({ id }) => {
        const task = summaries.get(id);
        if (!task) return undefined;
        if (task.person_id !== actingReader)
          return sponsorQuestion.action(task);
        const link = allowedRouteHref(
          webBase,
          scene.navigation,
          task.short_link ?? undefined,
          "task_link",
          { spaceId: scene.spaceId },
        );
        const text = sponsorQuestion.prompt(task, link);
        if (!text || !task.agent_name) return undefined;
        return (
          <PromptCopyAction
            size={phone ? "touch" : "md"}
            label={t("web.tasks.taskReview.copyPromptForAgent", {
              agent: task.agent_name,
            })}
            text={text}
            fallbackLabel={t("web.tasks.taskPage.continuePromptCopyFallback")}
          />
        );
      }}
      served={{
        counts,
        moreUnopened: inbox || undefined,
        more: new Set(
          taskGroupNames
            .map(viewGroup)
            .filter(
              (group) => cursors[group] && (!loading || loading === group),
            ),
        ),
        filtered,
        loading,
        failed: loading ? undefined : paging?.group,
        onMore: (group) => {
          void onMore(group);
        },
      }}
      filterFields={taskFilters(t, rows, personField, optimistic, readerId)}
      address={address}
      keptTask={keptRecord}
      onAddress={onAddress}
      onOpen={onOpen}
      onRetry={refresh}
    />
  );
  return (
    <>
      {sponsorQuestion.dialog}
      {list}
    </>
  );
}
