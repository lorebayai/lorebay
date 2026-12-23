import { host } from "@host";

import { listSpaceMembers } from "../../api/objects";
import { listTasks } from "../../api/tasks";
import { requestAddress } from "../../server/address";
import { call } from "../../server/caller";
import { gate } from "../../server/gate";
import { endSessionOnRefusal } from "../../server/session";
import { viewStateKey } from "../../shell/route-navigation";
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
import { apiInput, tasksQuery, type TasksSearch } from "./tasks-data";

type Params = { namespace: string; space: string };

async function readTasks(scope: Params, search: TasksSearch, address: string) {
  const query = tasksQuery(search);
  const [page, answer, members] = await Promise.all([
    readSpacePage(scope),
    call(listTasks, { ...scope, ...apiInput(query) }),
    call(listSpaceMembers, { ...scope, kind: "person", limit: 100 }).catch(
      (error: unknown) => {
        endSessionOnRefusal(error, address);
        return undefined;
      },
    ),
  ]);
  return {
    kind: "open",
    ...page,
    query,
    answer,
    members,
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
        people={
          members?.items.map(({ person: { username, name } }) => ({
            value: username,
            label: name,
          })) ?? []
        }
        webBase={host.bases.web}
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
