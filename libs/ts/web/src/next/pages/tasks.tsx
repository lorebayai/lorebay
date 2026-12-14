import { host } from "@host";
import { redirect } from "next/navigation";

import { listSpaceMembers } from "../../api/objects";
import { listTasks } from "../../api/tasks";
import { routePath } from "../../routes";
import { requestAddress, webAddress } from "../../server/address";
import { call } from "../../server/caller";
import { readDiscovery, readReleasedSurfaces } from "../../server/discovery";
import { readFrameProjection } from "../../server/frame";
import { visibleModeEntries } from "../../server/frame-counts";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import { endSessionOnRefusal } from "../../server/session";
import { readSpace } from "../../server/space";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import {
  viewStateKey,
  type RouteNavigation,
} from "../../shell/route-navigation";
import { DrawnNamespace } from "../layouts/current-namespace";
import LinkNoticePage from "./link-notice";
import { guardedRead } from "./read-guard";
import { TasksClient } from "./tasks-client";
import { apiInput, tasksQuery, type TasksSearch } from "./tasks-data";

type Params = { namespace: string; space: string };

async function readTasks(scope: Params, search: TasksSearch, address: string) {
  const query = tasksQuery(search);
  const [namespace, space, { frame }, released, answer, members, discovery] =
    await Promise.all([
      pageNamespace(),
      readSpace(scope.namespace, scope.space),
      readFrameProjection(),
      readReleasedSurfaces(),
      call(listTasks, { ...scope, ...apiInput(query) }),
      call(listSpaceMembers, { ...scope, kind: "person", limit: 100 }).catch(
        (error: unknown) => {
          endSessionOnRefusal(error, address);
          return undefined;
        },
      ),
      host.restrictedTo ? readDiscovery() : undefined,
    ]);
  const spaceEntries =
    discovery &&
    visibleModeEntries(
      host.restrictedTo?.({
        namespace,
        capabilities: discovery.capabilities,
        surfaces: released,
        space: { id: space.id, slug: space.slug },
      }),
    );
  const navigation: RouteNavigation = {
    released,
    namespace: namespace.slug,
    permissions: namespace.permissions,
    restrictedTo:
      spaceEntries?.filter((id) => frame.restrictedTo?.includes(id) ?? true) ??
      frame.restrictedTo,
    spaces: [
      {
        id: space.id,
        href: routePath("space", {
          namespace: namespace.slug,
          space: space.slug,
        }),
        lead: space.role === "owner" || space.role === "admin",
      },
    ],
  };
  return {
    kind: "open",
    namespace,
    space,
    query,
    answer,
    members,
    navigation,
    readAt: Date.now(),
  } as const;
}

export default async function TasksPage({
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
  if (result.kind === "failed") {
    const base = new URL(host.bases.web);
    const { pathname, search } = new URL(address, base);
    return (
      <AddressStateView
        state="error"
        detail={result.detail}
        retryHref={new URL(pathname + search, base.origin).href}
      />
    );
  }
  if (result.value.kind === "notice") return <LinkNoticePage />;
  const { namespace, space, query, answer, members, navigation, readAt } =
    result.value;
  const scope = await params;
  if (space.slug !== scope.space) {
    const target = webAddress(
      host.bases,
      routePath("tasks", { ...scope, space: space.slug }),
    );
    target.search = new URL(address, host.bases.web).search;
    redirect(target.href);
  }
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
        role={space.role}
        reader={space.caller_person}
        query={query}
        first={answer}
        readAt={readAt}
        people={
          members?.items.map(({ username, name }) => ({
            value: username,
            label: name,
          })) ?? []
        }
        webBase={host.bases.web}
      />
    </>
  );
}
