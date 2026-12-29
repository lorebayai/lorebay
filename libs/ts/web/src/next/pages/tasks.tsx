import { host } from "@host";
import { getLocale, getTranslations } from "next-intl/server";
import { pageTitleMetadata } from "../page-metadata";

import { listInbox } from "../../api/notifications";
import { listPeople } from "../../api/people";
import {
  listTaskOutcomes,
  listTasks,
  readTask,
  type TaskSummary,
} from "../../api/tasks";
import { isReleased } from "../../capabilities";
import { requestAddress } from "../../server/address";
import { call } from "../../server/caller";
import { getConfig } from "../../server/config";
import { readDiscovery } from "../../server/discovery";
import { gate } from "../../server/gate";
import { endSessionOnRefusal } from "../../server/session";
import { viewStateKey } from "../../shell/route-navigation";
import { slotContext } from "../../slots";
import { MAX_LIST_PAGE } from "../../web-settings";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import LinkNoticePage from "./link-notice";
import { guardedRead } from "./read-guard";
import {
  readSpacePage,
  redirectToCurrentSpace,
  SpacePageFailure,
} from "./space-page";
import { TaskOutcomesClient } from "./task-outcomes-client";
import { TasksClient } from "./tasks-client";
import {
  apiInput,
  tasksQuery,
  type TasksAnswer,
  type TasksQuery,
  type TasksSearch,
} from "./tasks-data";

export const generateMetadata = pageTitleMetadata("tasks");

type Params = { namespace: string; space: string };
type WaitingSourceGroup = "waiting_on_people" | "to_review";

// The list leaves out a task Done past seven days, so an unopened one is read by itself.
async function readUnopened(
  namespaceId: string,
  spaceId: string,
  { items }: TasksAnswer,
  query: TasksQuery,
  rows: number,
  address: string,
) {
  const skip = (error: unknown) => {
    endSessionOnRefusal(error, address);
    return undefined;
  };
  const listed = new Map(items.map((task) => [task.task_id, task]));
  // Keep presentation params out of the filter check; only server filters hide unopened rows.
  const filtered = Boolean(
    query.q ||
    query.agent ||
    query.person ||
    query.goal ||
    query.state ||
    query.own,
  );
  const unopened: TaskSummary[] = [];
  let cursor: string | undefined;
  do {
    const finished = await call(listInbox, {
      namespace: namespaceId,
      space: spaceId,
      agent: query.agent,
      new_work: true,
      limit: rows,
      cursor,
    }).catch(skip);
    const tasks = await Promise.all(
      (finished?.items ?? []).map(async ({ record_id }) => {
        if (!record_id) return undefined;
        const task: TaskSummary | undefined =
          listed.get(record_id) ??
          (filtered
            ? undefined
            : await call(readTask, {
                namespace: namespaceId,
                space: spaceId,
                task: record_id,
              }).catch(skip));
        return task?.group === "done" || task?.group === null
          ? task
          : undefined;
      }),
    );
    unopened.push(...tasks.filter((task) => task !== undefined));
    cursor = finished?.next_cursor ?? undefined;
  } while (cursor && unopened.length <= rows);
  return {
    unopened: unopened.slice(0, rows),
    moreUnopened: !filtered && unopened.length > rows,
  };
}

const canonicalId = /^[\da-f]{8}-(?:[\da-f]{4}-){3}[\da-f]{12}$/u;
const idShaped =
  /^(?:urn:uuid:)?\{?[\da-f]{8}-?(?:[\da-f]{4}-?){3}[\da-f]{12}\}?$/iu;

// Resolve legacy username addresses to an ID before paging so renames can't shift cursors.
async function resolvePersonId(
  namespaceId: string,
  person: string | undefined,
  address: string,
): Promise<string | undefined> {
  if (!person || canonicalId.test(person) || idShaped.test(person)) {
    return person;
  }
  const found = await call(listPeople, {
    namespace: namespaceId,
    find: person,
    former: true,
    limit: 5,
  }).catch((error: unknown) => {
    endSessionOnRefusal(error, address);
    return undefined;
  });
  const exact = found?.items.find(
    (entry) => entry.username.toLowerCase() === person.toLowerCase(),
  );
  return exact?.id ?? person;
}

async function readChosenPerson(
  namespace: string,
  value: string | undefined,
  { items }: TasksAnswer,
  address: string,
) {
  if (!value) return undefined;
  const [row] = items;
  if (row) return { value: row.person_id, label: row.person };
  if (!idShaped.test(value)) return { value, label: value };
  const label = canonicalId.test(value)
    ? await call(listPeople, {
        namespace,
        person_id: [value],
        former: true,
        limit: 1,
      })
        .then((people) => people.items[0]?.name)
        .catch((error: unknown) => {
          endSessionOnRefusal(error, address);
          return undefined;
        })
    : undefined;
  const t = await getTranslations();
  return { value, label: label ?? t("web.tasks.listFilters.unknownPerson") };
}

// Drain waiting_on_people and to_review up to `waitingPages` pages at MAX_LIST_PAGE each.
async function drainWaitingGroups(
  scope: { namespace: string; space: string },
  query: TasksQuery,
  first: TasksAnswer,
  waitingPages: number,
  address: string,
): Promise<{ answer: TasksAnswer; waitingOverflow: boolean }> {
  const groups = first.groups
    ? first.groups.map((entry) => ({ ...entry }))
    : [];
  const items = [...first.items];
  const seen = new Set(items.map((item) => item.task_id));
  const sources: WaitingSourceGroup[] = ["waiting_on_people", "to_review"];
  let waitingOverflow = false;

  await Promise.all(
    sources.map(async (groupName) => {
      const entry = groups.find((g) => g.group === groupName);
      if (!entry?.next_cursor) return;
      let cursor: string | null = entry.next_cursor;
      let pagesRead = 1;
      while (cursor && pagesRead < waitingPages) {
        const next: TasksAnswer | undefined = await call(listTasks, {
          ...scope,
          group: groupName,
          cursor,
          without_prompt: true,
          ...apiInput(query, MAX_LIST_PAGE),
        }).catch((error: unknown) => {
          endSessionOnRefusal(error, address);
          return undefined;
        });
        if (!next) break;
        for (const item of next.items) {
          if (!seen.has(item.task_id)) {
            seen.add(item.task_id);
            items.push(item);
          }
        }
        cursor = next.next_cursor;
        pagesRead += 1;
      }
      entry.next_cursor = cursor;
      if (cursor) waitingOverflow = true;
    }),
  );

  return {
    answer: {
      ...first,
      items,
      groups: first.groups ? groups : undefined,
    },
    waitingOverflow,
  };
}

function parseUrlViewOverride(
  view: string | string[] | undefined,
): "list" | "board" | "map" | undefined {
  if (view === "list" || view === "board" || view === "map") return view;
  return undefined;
}

async function readTasks(scope: Params, search: TasksSearch, address: string) {
  const config = getConfig().lists;
  const rawQuery = tasksQuery(search);
  const urlViewOverride = parseUrlViewOverride(search.view);
  const [page, discovery] = await Promise.all([
    readSpacePage(scope),
    host.slots.spaceBanner ? readDiscovery() : undefined,
  ]);
  const resolvedPerson = await resolvePersonId(
    page.namespace.id,
    rawQuery.person,
    address,
  );
  const query: TasksQuery = resolvedPerson
    ? { ...rawQuery, person: resolvedPerson }
    : rawQuery;
  const idScope = {
    namespace: page.namespace.id,
    space: page.space.id,
  };
  const firstAnswer = await call(listTasks, {
    ...idScope,
    ...apiInput(query, config.rows),
  }).catch((error: unknown) => {
    endSessionOnRefusal(error, address);
    return undefined;
  });

  if (!firstAnswer) {
    return {
      kind: "open",
      ...page,
      unopened: [],
      moreUnopened: false,
      query,
      answer: undefined,
      waitingOverflow: false,
      chosenPerson: undefined,
      urlViewOverride,
      discovery,
      readAt: Date.now(),
      initialError: true,
    } as const;
  }

  const { answer, waitingOverflow } = await drainWaitingGroups(
    idScope,
    query,
    firstAnswer,
    config.waitingPages,
    address,
  );
  const chosenPerson = await readChosenPerson(
    page.namespace.id,
    query.person,
    answer,
    address,
  );
  const finished = isReleased("inbox", page.navigation.released)
    ? await readUnopened(
        page.namespace.id,
        page.space.id,
        answer,
        query,
        config.rows,
        address,
      )
    : { unopened: [], moreUnopened: false };

  return {
    kind: "open",
    ...page,
    ...finished,
    query,
    answer,
    waitingOverflow,
    chosenPerson,
    urlViewOverride,
    discovery,
    readAt: Date.now(),
    initialError: false,
  } as const;
}

async function readOutcomesOrTasks(
  scope: Params,
  search: TasksSearch,
  address: string,
) {
  const view = typeof search.view === "string" ? search.view : undefined;
  if (view === "outcomes") {
    const rows = getConfig().lists.rows;
    const [page, discovery] = await Promise.all([
      readSpacePage(scope),
      host.slots.spaceBanner ? readDiscovery() : undefined,
    ]);
    if (
      isReleased("figures", page.navigation.released) &&
      isReleased("returned_failed", page.navigation.released)
    ) {
      const outcomes = await call(listTaskOutcomes, {
        namespace: page.namespace.id,
        space: page.space.id,
        limit: rows,
      });
      return {
        kind: "outcomes",
        ...page,
        outcomes,
        discovery,
        readAt: Date.now(),
      } as const;
    }
  }
  return readTasks(scope, search, address);
}

async function TasksPage({
  params,
  searchParams,
}: {
  params: Promise<Params>;
  searchParams: Promise<TasksSearch>;
}) {
  const address = await requestAddress();
  const result = await guardedRead(address, async () => {
    const access = await gate("tasks");
    if (access.kind === "notice") return { kind: "notice" } as const;
    const [scope, search] = await Promise.all([params, searchParams]);
    return readOutcomesOrTasks(scope, search, address);
  });
  if (result.kind === "failed")
    return <SpacePageFailure address={address} detail={result.detail} />;
  if (result.value.kind === "notice") return <LinkNoticePage />;
  if (result.value.kind === "outcomes") {
    const { namespace, space, navigation, outcomes, discovery, readAt } =
      result.value;
    const locale = await getLocale();
    redirectToCurrentSpace(address, "tasks", await params, space);
    return (
      <>
        <DrawnNamespace id={namespace.id} address={address} />
        <TaskOutcomesClient
          key={viewStateKey(namespace.id, space.id)}
          scene={{
            namespace: namespace.slug,
            spaceId: space.id,
            spaceSlug: space.slug,
            navigation,
          }}
          webBase={host.bases.web}
          initialItems={outcomes.items}
          initialCursor={outcomes.next_cursor}
          readAt={readAt}
          spaceBanner={
            discovery &&
            host.slots.spaceBanner?.(
              slotContext(
                discovery,
                namespace,
                { id: space.id, slug: space.slug },
                locale,
              ),
            )
          }
        />
      </>
    );
  }
  const {
    namespace,
    space,
    closed,
    query,
    answer,
    waitingOverflow,
    navigation,
    readAt,
    initialError,
    urlViewOverride,
  } = result.value;
  const { chosenPerson, unopened, moreUnopened, discovery } = result.value;
  const locale = await getLocale();
  redirectToCurrentSpace(address, "tasks", await params, space);
  return (
    <>
      <DrawnNamespace id={namespace.id} address={address} />
      <TasksClient
        key={viewStateKey(namespace.id, space.id)}
        scene={{
          namespace: namespace.slug,
          spaceId: space.id,
          spaceSlug: space.slug,
          navigation,
        }}
        reader={space.caller_person}
        readerId={namespace.person_id}
        query={query}
        first={answer ?? { items: [], next_cursor: null, groups: [] }}
        initialError={initialError}
        waitingOverflow={waitingOverflow}
        urlViewOverride={urlViewOverride}
        readAt={readAt}
        unopened={unopened}
        moreUnopened={moreUnopened}
        chosenPerson={chosenPerson}
        webBase={host.bases.web}
        spaceBanner={
          discovery &&
          host.slots.spaceBanner?.(
            slotContext(
              discovery,
              namespace,
              { id: space.id, slug: space.slug },
              locale,
            ),
          )
        }
        readOnly={Boolean(closed)}
        canConnect={
          namespace.permissions.has("write_content") &&
          space.role !== "viewer" &&
          !closed
        }
      />
    </>
  );
}

export default withAreas(
  ["ui.files", "goals", "requests", "spaces", "web.taskBoard", "web.tasks"],
  TasksPage,
);
