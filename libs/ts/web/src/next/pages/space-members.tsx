import { host } from "@host";
import { getLocale, getTranslations } from "next-intl/server";
import { pageTitleMetadata } from "../page-metadata";

import { listAgents, type ListedAgent } from "../../api/agents";
import type { Person } from "../../api/people";
import {
  listSpaceRequests,
  type SpaceRequestSummary,
} from "../../api/space-members";
import { readTaskById } from "../../api/tasks";
import { isReleased } from "../../capabilities";
import { requestAddress } from "../../server/address";
import { call } from "../../server/caller";
import { getConfig } from "../../server/config";
import { readDiscovery } from "../../server/discovery";
import { readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import { readAllPeople, walkMembers } from "../../server/people-data";
import { endSessionOnRefusal } from "../../server/session";
import { routeIsVisible, viewStateKey } from "../../shell/route-navigation";
import { slotContext } from "../../slots";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import LinkNoticePage from "./link-notice";
import { inboxAddress } from "./notice-namespace";
import type { Search } from "./query-values";
import { guardedRead } from "./read-guard";
import { SpaceMembersClient } from "./space-members-client";
import {
  addRolesFor,
  candidates,
  membersQuery,
  rosterRows,
  viewRole,
  waitingItems,
} from "./space-members-data";
import {
  readSpacePage,
  redirectToCurrentSpace,
  SpacePageFailure,
} from "./space-page";

export const generateMetadata = pageTitleMetadata("space_members");

type Params = { namespace: string; space: string };

const parallelTaskReads = 6;

async function readPendingRequests(
  { namespace, space }: Awaited<ReturnType<typeof readSpacePage>>,
  address: string,
): Promise<{
  requests: SpaceRequestSummary[];
  incomplete: boolean;
}> {
  const requests: SpaceRequestSummary[] = [];
  const seen = new Set<string>();
  try {
    let cursor: string | undefined;
    do {
      const page = await call(listSpaceRequests, {
        namespace: namespace.id,
        space: space.id,
        status: "pending",
        limit: 100,
        cursor,
      });
      for (const item of page.items) {
        if (seen.has(item.id)) continue;
        seen.add(item.id);
        requests.push(item);
      }
      const next = page.next_cursor ?? undefined;
      if (next === cursor) break;
      cursor = next;
    } while (cursor);
    return { requests, incomplete: false };
  } catch (error) {
    endSessionOnRefusal(error, address);
    return { requests, incomplete: true };
  }
}

function joinOkHrefs(
  requests: readonly SpaceRequestSummary[],
  namespaceId: string,
  reader: string,
): ReadonlyMap<string, string> {
  const found = new Map<string, string>();
  for (const item of requests) {
    const { requester_agent_id: agent, agent_join: join } = item;
    if (
      agent &&
      join?.state === "pending" &&
      join.waiting_on.includes(reader) &&
      !found.has(agent)
    ) {
      found.set(agent, inboxAddress(namespaceId, item.id).href);
    }
  }
  return found;
}

async function readSpaceAgents(
  namespaceId: string,
  spaceId: string,
  all: boolean,
  address: string,
): Promise<ReadonlyMap<string, ListedAgent>> {
  const byId = new Map<string, ListedAgent>();
  try {
    let cursor: string | undefined;
    do {
      const page = await call(listAgents, {
        namespace: namespaceId,
        space: [spaceId],
        limit: 100,
        ...(all ? { all: true } : {}),
        cursor,
      });
      for (const item of page.items) {
        byId.set(item.id, item);
      }
      const next = page.next_cursor ?? undefined;
      if (next === cursor) break;
      cursor = next;
    } while (cursor);
  } catch (error) {
    endSessionOnRefusal(error, address);
    return new Map();
  }
  return byId;
}

async function readTaskTitlesById(
  namespaceId: string,
  spaceId: string,
  agents: ReadonlyMap<string, ListedAgent>,
  address: string,
): Promise<ReadonlyMap<string, string>> {
  const ids = new Set<string>();
  for (const agent of agents.values()) {
    const task = agent.current_task;
    if (task && task.space.id === spaceId) ids.add(task.task_id);
  }
  const list = [...ids];
  if (!list.length) return new Map();
  const titles = new Map<string, string>();
  let index = 0;
  async function worker() {
    while (index < list.length) {
      const taskId = list[index++];
      if (!taskId) continue;
      try {
        const detail = await call(readTaskById, {
          namespace: namespaceId,
          task: taskId,
        });
        const title = detail.title.trim();
        if (title) titles.set(taskId, title);
      } catch (error) {
        endSessionOnRefusal(error, address);
      }
    }
  }
  await Promise.all(
    Array.from({ length: Math.min(parallelTaskReads, list.length) }, () =>
      worker(),
    ),
  );
  return titles;
}

async function readSpaceMembers(
  scope: Params,
  search: Search,
  address: string,
) {
  const page = await readSpacePage(scope);
  if (page.space.slug !== scope.space) {
    return { kind: "redirect", space: page.space } as const;
  }

  const personal = page.namespace.kind === "personal";
  const availableRoles = page.closed
    ? undefined
    : addRolesFor(page.space.role, {
        personal,
        adders: page.space.settings?.adders,
      });
  const canManageAgents = page.namespace.permissions.has("manage_agents");

  const [current, former, timeZone, discovery, people, agentStates] =
    await Promise.all([
      walkMembers(page.namespace.id, page.space.id, false),
      walkMembers(page.namespace.id, page.space.id, true),
      readFrameTimeZone(),
      readDiscovery(),
      availableRoles !== undefined
        ? readAllPeople(page.namespace.id, page.space.id).catch(
            (error: unknown) => {
              endSessionOnRefusal(error, address);
              return [] as Person[];
            },
          )
        : Promise.resolve([] as Person[]),
      readSpaceAgents(
        page.namespace.id,
        page.space.id,
        canManageAgents,
        address,
      ),
    ]);

  const reader = page.namespace.person_id;
  const inboxReleased = isReleased("inbox", new Set(discovery.surfaces));
  const [pendingResult, taskTitlesById] = await Promise.all([
    reader && inboxReleased
      ? readPendingRequests(page, address)
      : Promise.resolve({
          requests: [] as SpaceRequestSummary[],
          incomplete: false,
        }),
    readTaskTitlesById(page.namespace.id, page.space.id, agentStates, address),
  ]);

  return {
    kind: "ready",
    ...page,
    waitingRequests: pendingResult.requests,
    waitingIncomplete: pendingResult.incomplete,
    agentStates,
    taskTitlesById,
    canManageAgents,
    okHrefs:
      reader && inboxReleased
        ? joinOkHrefs(pendingResult.requests, page.namespace.id, reader)
        : undefined,
    current,
    former,
    timeZone,
    discovery,
    people,
    query: membersQuery(search),
    availableRoles,
    clock: Date.now(),
  } as const;
}

async function SpaceMembersPage({
  params,
  searchParams,
}: {
  params: Promise<Params>;
  searchParams: Promise<Search>;
}) {
  const address = await requestAddress();
  const result = await guardedRead(address, async () => {
    const access = await gate("space_members");
    if (access.kind === "notice") return { kind: "notice" } as const;
    const [scope, search] = await Promise.all([params, searchParams]);
    return readSpaceMembers(scope, search, address);
  });

  if (result.kind === "failed") {
    return <SpacePageFailure address={address} detail={result.detail} />;
  }
  if (result.value.kind === "notice") return <LinkNoticePage />;
  if (result.value.kind === "redirect") {
    redirectToCurrentSpace(
      address,
      "space_members",
      await params,
      result.value.space,
    );
    return null;
  }

  const {
    namespace,
    space,
    navigation,
    current,
    former,
    timeZone,
    discovery,
    people,
    query,
    availableRoles,
    clock,
    okHrefs,
    waitingRequests,
    waitingIncomplete,
    agentStates,
    taskTitlesById,
    canManageAgents,
  } = result.value;

  const [locale, t] = await Promise.all([getLocale(), getTranslations()]);
  const canOpenAgentPage = routeIsVisible(navigation, "agent");
  const rows = rosterRows(current, former, {
    locale,
    reader: namespace.person_id,
    role: space.role,
    organization: namespace.name,
    timeZone,
    clock,
    spaceId: space.id,
    namespaceSlug: namespace.slug,
    webBase: host.bases.web,
    canManageAgents,
    canOpenAgentPage,
    waitingRequests,
    agentStates,
    taskTitlesById,
    okHrefs,
    t,
  });
  const waiting = waitingItems(waitingRequests, {
    reader: namespace.person_id,
    inboxHref: (id) => inboxAddress(namespace.id, id).href,
    clock,
    locale,
    timeZone,
    t,
  });
  const ctx = slotContext(
    discovery,
    namespace,
    { id: space.id, slug: space.slug },
    locale,
  );

  return (
    <>
      <DrawnNamespace id={namespace.id} address={address} />
      <SpaceMembersClient
        key={viewStateKey(namespace.id, space.id)}
        namespace={{
          id: namespace.id,
          slug: namespace.slug,
          name: namespace.name,
          kind: namespace.kind,
        }}
        space={{
          id: space.id,
          slug: space.slug,
          name: space.name,
          closed: result.value.closed,
          holdSentence: space.hold?.sentence,
          role: space.role,
        }}
        reader={namespace.person_id}
        navigation={navigation}
        webBase={host.bases.web}
        connectCheck={getConfig().connect}
        rows={rows}
        waiting={waiting}
        waitingIncomplete={waitingIncomplete}
        query={query}
        add={
          availableRoles
            ? {
                candidates: candidates(people),
                availableRoles,
                defaultRole: viewRole(
                  space.settings?.joining_role ?? "contributor",
                ),
                searchLabel: t("web.spaceManage.membersPage.searchLabel"),
              }
            : undefined
        }
        spaceBanner={host.slots.spaceBanner?.(ctx)}
        addPeopleOutside={
          result.value.closed ? undefined : host.slots.addPeopleOutside?.(ctx)
        }
        spaceMembersEnd={
          result.value.closed === "archived"
            ? undefined
            : host.slots.spaceMembersEnd?.(ctx)
        }
        personalSpaceLineEnd={host.slots.personalSpaceLineEnd?.(ctx)}
      />
    </>
  );
}

export default withAreas(
  ["agents", "web.connectAi", "requests", "spaceManage", "spaces", "ui.people"],
  SpaceMembersPage,
);
