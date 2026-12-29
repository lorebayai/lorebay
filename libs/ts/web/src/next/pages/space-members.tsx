import { host } from "@host";
import { getLocale, getTranslations } from "next-intl/server";
import { pageTitleMetadata } from "../page-metadata";

import type { Person } from "../../api/people";
import { listSpaceRequests } from "../../api/space-members";
import { isReleased } from "../../capabilities";
import { requestAddress } from "../../server/address";
import { call } from "../../server/caller";
import { getConfig } from "../../server/config";
import { readDiscovery } from "../../server/discovery";
import { readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import { readAllPeople, walkMembers } from "../../server/people-data";
import { endSessionOnRefusal } from "../../server/session";
import { viewStateKey } from "../../shell/route-navigation";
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
} from "./space-members-data";
import {
  readSpacePage,
  redirectToCurrentSpace,
  SpacePageFailure,
} from "./space-page";

export const generateMetadata = pageTitleMetadata("space_members");

type Params = { namespace: string; space: string };

/** By waiting agent: the request in which the reader gives it their OK. */
async function readOkRequests(
  { namespace, space }: Awaited<ReturnType<typeof readSpacePage>>,
  reader: string,
  address: string,
): Promise<ReadonlyMap<string, string>> {
  const found = new Map<string, string>();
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
        const { requester_agent_id: agent, agent_join: join } = item;
        if (
          agent &&
          join?.state === "pending" &&
          join.waiting_on.includes(reader)
        ) {
          found.set(agent, inboxAddress(namespace.id, item.id).href);
        }
      }
      const next = page.next_cursor ?? undefined;
      if (next === cursor) break;
      cursor = next;
    } while (cursor);
  } catch (error) {
    endSessionOnRefusal(error, address);
  }
  return found;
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
  const spaceScope = {
    namespace: page.namespace.slug,
    space: page.space.slug,
  };

  const [current, former, timeZone, discovery, people] = await Promise.all([
    walkMembers(spaceScope.namespace, spaceScope.space, false),
    walkMembers(spaceScope.namespace, spaceScope.space, true),
    readFrameTimeZone(),
    readDiscovery(),
    availableRoles !== undefined
      ? readAllPeople(spaceScope.namespace, page.space.id).catch(
          (error: unknown) => {
            endSessionOnRefusal(error, address);
            return [] as Person[];
          },
        )
      : Promise.resolve([] as Person[]),
  ]);

  const reader = page.namespace.person_id;
  const okHrefs =
    reader &&
    isReleased("inbox", new Set(discovery.surfaces)) &&
    current.some(({ agents }) =>
      agents.some(({ state }) => state === "pending"),
    )
      ? await readOkRequests(page, reader, address)
      : undefined;

  return {
    kind: "ready",
    ...page,
    okHrefs,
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
  } = result.value;

  const [locale, t] = await Promise.all([getLocale(), getTranslations()]);
  const rows = rosterRows(current, former, {
    locale,
    reader: namespace.person_id,
    role: space.role,
    organization: namespace.name,
    timeZone,
    clock,
    okHrefs,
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
          visibility:
            space.visibility === "private"
              ? "Private"
              : space.visibility === "open"
                ? "Open"
                : undefined,
          role: space.role,
        }}
        reader={namespace.person_id}
        navigation={navigation}
        webBase={host.bases.web}
        connectCheck={getConfig().connect}
        rows={rows}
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
  ["agents", "web.connectAi", "requests", "spaceManage", "spaces"],
  SpaceMembersPage,
);
