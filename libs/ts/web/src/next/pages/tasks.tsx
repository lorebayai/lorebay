import { host } from "@host";
import { personLabel } from "@lorebay/ui/person-label";
import { getLocale, getTranslations } from "next-intl/server";
import { pageTitleMetadata } from "../page-metadata";

import { listInbox } from "../../api/notifications";
import { getGoal } from "../../api/objects";
import { listPeople } from "../../api/people";
import {
  listTaskOutcomes,
  listTasks,
  readTask,
  type WebTaskSummary,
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
  const unopened: WebTaskSummary[] = [];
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
        const listedTask = listed.get(record_id);
        const task =
          listedTask ??
          (filtered
            ? undefined
            : await call(readTask, {
                namespace: namespaceId,
                space: spaceId,
                task: record_id,
              }).catch(skip));
        if (task?.group === "done") return { ...task, group: "done" as const };
        if (task?.group === null) return { ...task, group: null };
        return undefined;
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

// Only the lowercase, hyphenated form is an ID; another UUID form names nobody.
const canonicalId = /^[\da-f]{8}-(?:[\da-f]{4}-){3}[\da-f]{12}$/u;
const idShaped =
  /^(?:urn:uuid:)?\{?[\da-f]{8}-?(?:[\da-f]{4}-?){3}[\da-f]{12}\}?$/iu;

// Each row of a list filtered by a person names them, so only an empty one asks.
async function readChosenPerson(
  namespace: string,
  value: string | undefined,
  { items }: TasksAnswer,
  address: string,
) {
  if (!value) return undefined;
  const t = await getTranslations();
  const [row] = items;
  if (row) {
    return {
      value: row.person_id,
      label: personLabel(t, { name: row.person, former: row.person_former }),
    };
  }
  if (!idShaped.test(value)) return { value, label: value };
  const label = canonicalId.test(value)
    ? await call(listPeople, {
        namespace,
        person_id: [value],
        former: true,
        limit: 1,
      })
        .then((people) => {
          const person = people.items[0];
          return person
            ? personLabel(t, {
                name: person.name,
                former: person.removed_at !== null,
              })
            : undefined;
        })
        .catch((error: unknown) => {
          endSessionOnRefusal(error, address);
          return undefined;
        })
    : undefined;
  return { value, label: label ?? t("web.tasks.listFilters.unknownPerson") };
}

async function readChosenGoal(
  namespace: string,
  space: string,
  value: string | undefined,
  { items }: TasksAnswer,
  address: string,
) {
  if (!value) return undefined;
  const matched = items.find(
    (item) => item.goal && (item.goal.id === value || item.goal.key === value),
  )?.goal;
  if (matched) return { value: matched.id, label: matched.title };
  const goal = await call(getGoal, { namespace, space, goal: value })
    .then((answer) => ({ value: answer.id, label: answer.title }))
    .catch((error: unknown) => {
      endSessionOnRefusal(error, address);
      return undefined;
    });
  return goal;
}

function urlViewOverride(
  search: TasksSearch,
): "list" | "board" | "map" | undefined {
  const view = typeof search.view === "string" ? search.view : undefined;
  if (view === "list" || view === "board" || view === "map") return view;
  return undefined;
}

async function readTasks(scope: Params, search: TasksSearch, address: string) {
  const rows = getConfig().lists.rows;
  const query = tasksQuery(search);
  const [page, answer, discovery] = await Promise.all([
    readSpacePage(scope),
    call(listTasks, { ...scope, ...apiInput(query, rows) }),
    host.slots.spaceBanner ? readDiscovery() : undefined,
  ]);
  const [chosenPerson, chosenGoal] = await Promise.all([
    readChosenPerson(scope.namespace, query.person, answer, address),
    readChosenGoal(
      page.namespace.id,
      page.space.id,
      query.goal,
      answer,
      address,
    ),
  ]);
  const finished = isReleased("inbox", page.navigation.released)
    ? await readUnopened(
        page.namespace.id,
        page.space.id,
        answer,
        query,
        rows,
        address,
      )
    : { unopened: [], moreUnopened: false };
  return {
    kind: "open",
    ...page,
    ...finished,
    query,
    urlViewOverride: urlViewOverride(search),
    answer,
    chosenPerson,
    chosenGoal,
    discovery,
    readAt: Date.now(),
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
    urlViewOverride: viewOverride,
    answer,
    navigation,
    readAt,
  } = result.value;
  const { chosenPerson, chosenGoal, unopened, moreUnopened, discovery } =
    result.value;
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
        urlViewOverride={viewOverride}
        first={answer}
        readAt={readAt}
        unopened={unopened}
        moreUnopened={moreUnopened}
        chosenPerson={chosenPerson}
        chosenGoal={chosenGoal}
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
