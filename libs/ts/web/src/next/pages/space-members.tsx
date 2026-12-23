import { host } from "@host";
import { getLocale } from "next-intl/server";

import type { Person } from "../../api/people";
import { listMembers, type SpaceMemberGroup } from "../../api/space-members";
import { requestAddress } from "../../server/address";
import { call } from "../../server/caller";
import { readDiscovery } from "../../server/discovery";
import { readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import { readAllPeople } from "../../server/people-data";
import { endSessionOnRefusal } from "../../server/session";
import { viewStateKey } from "../../shell/route-navigation";
import { slotContext } from "../../slots";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import LinkNoticePage from "./link-notice";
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

type Params = { namespace: string; space: string };

async function walkMembers(
  namespace: string,
  space: string,
  former: boolean,
): Promise<SpaceMemberGroup[]> {
  const items: SpaceMemberGroup[] = [];
  let cursor: string | undefined;
  do {
    const page = await call(listMembers, {
      namespace,
      space,
      limit: 100,
      cursor,
      ...(former ? { former: true } : {}),
    });
    items.push(...page.items);
    const next = page.next_cursor ?? undefined;
    if (next === cursor) break;
    cursor = next;
  } while (cursor);
  return items;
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
  const availableRoles = addRolesFor(page.space.role, {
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
      ? readAllPeople(spaceScope.namespace).catch((error: unknown) => {
          endSessionOnRefusal(error, address);
          return [] as Person[];
        })
      : Promise.resolve([] as Person[]),
  ]);

  return {
    kind: "ready",
    ...page,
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
  } = result.value;

  const locale = await getLocale();
  const rows = rosterRows(current, former, {
    locale,
    reader: namespace.person_id,
    role: space.role,
    timeZone,
    clock,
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
          visibility:
            space.visibility === "private"
              ? "Private"
              : space.visibility === "open"
                ? "Open"
                : undefined,
        }}
        reader={namespace.person_id}
        navigation={navigation}
        webBase={host.bases.web}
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
                searchLabel: "Name or username",
              }
            : undefined
        }
        spaceBanner={host.slots.spaceBanner?.(ctx)}
        personalSpaceLineEnd={host.slots.personalSpaceLineEnd?.(ctx)}
      />
    </>
  );
}

export default withAreas(["agents", "requests", "spaces"], SpaceMembersPage);
