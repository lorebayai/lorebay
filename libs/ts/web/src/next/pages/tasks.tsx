import { host } from "@host";
import { getLocale } from "next-intl/server";

import { listInbox } from "../../api/notifications";
import { listSpaceMembers } from "../../api/objects";
import { listTasks, readTask, type TaskSummary } from "../../api/tasks";
import { isReleased } from "../../capabilities";
import { requestAddress } from "../../server/address";
import { call } from "../../server/caller";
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
import { TasksClient } from "./tasks-client";
import {
  apiInput,
  tasksQuery,
  type TasksAnswer,
  type TasksQuery,
  type TasksSearch,
} from "./tasks-data";

type Params = { namespace: string; space: string };

// The list leaves out a task Done past seven days, so an unopened one is read by itself.
async function readUnopened(
  namespaceId: string,
  spaceId: string,
  { items }: TasksAnswer,
  query: TasksQuery,
  address: string,
) {
  const skip = (error: unknown) => {
    endSessionOnRefusal(error, address);
    return undefined;
  };
  const listed = new Map(items.map((task) => [task.task_id, task]));
  // Only the server can apply a filter to a task the list didn't give.
  const filtered = Object.values({ ...query, group: undefined }).some(Boolean);
  const unopened: TaskSummary[] = [];
  let cursor: string | undefined;
  // New for you also lists tasks of other groups, so one page may not hold 20 Done ones.
  do {
    const finished = await call(listInbox, {
      namespace: namespaceId,
      space: spaceId,
      agent: query.agent,
      new_work: true,
      limit: 20,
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
  } while (cursor && unopened.length <= 20);
  return {
    unopened: unopened.slice(0, 20),
    // A filtered list can't tell what else in the Inbox matches it.
    moreUnopened: !filtered && unopened.length > 20,
  };
}

async function readTasks(scope: Params, search: TasksSearch, address: string) {
  const query = tasksQuery(search);
  const [page, answer, members, discovery] = await Promise.all([
    readSpacePage(scope),
    call(listTasks, { ...scope, ...apiInput(query) }),
    call(listSpaceMembers, { ...scope, kind: "person", limit: 100 }).catch(
      (error: unknown) => {
        endSessionOnRefusal(error, address);
        return undefined;
      },
    ),
    host.slots.spaceBanner ? readDiscovery() : undefined,
  ]);
  const finished = isReleased("inbox", page.navigation.released)
    ? await readUnopened(
        page.namespace.id,
        page.space.id,
        answer,
        query,
        address,
      )
    : { unopened: [], moreUnopened: false };
  return {
    kind: "open",
    ...page,
    ...finished,
    query,
    answer,
    members,
    discovery,
    readAt: Date.now(),
  } as const;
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
    return readTasks(scope, search, address);
  });
  if (result.kind === "failed")
    return <SpacePageFailure address={address} detail={result.detail} />;
  if (result.value.kind === "notice") return <LinkNoticePage />;
  const { namespace, space, query, answer, members, navigation, readAt } =
    result.value;
  const { unopened, moreUnopened, discovery } = result.value;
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
        first={answer}
        readAt={readAt}
        unopened={unopened}
        moreUnopened={moreUnopened}
        people={
          members?.items.map(({ person: { username, name } }) => ({
            value: username,
            label: name,
          })) ?? []
        }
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
        canConnect={
          namespace.permissions.has("write_content") &&
          space.role !== "viewer" &&
          space.state !== "archived"
        }
      />
    </>
  );
}

export default withAreas(
  ["agents", "files", "goals", "requests", "spaces", "tasks"],
  TasksPage,
);
