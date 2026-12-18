import { host } from "@host";
import { notFound } from "next/navigation";

import { isReleased } from "../../capabilities";
import { releasedRoles } from "../../host";
import { requestAddress } from "../../server/address";
import { readDiscovery } from "../../server/discovery";
import { frameAvailability } from "../../server/frame-counts";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import { SettingsReadFailure } from "../../shell/settings-section";
import { slotContext } from "../../slots";
import { DrawnNamespace } from "../layouts/current-namespace";
import LinkNoticePage from "./link-notice";
import { MembersClient } from "./members-client";
import { membersQuery } from "./members-query";
import {
  projectMember,
  readMemberByUsername,
  readPeoplePage,
  readSponsoredAgents,
} from "../../server/people-data";
import type { Search } from "./query-values";
import { guardedRead } from "./read-guard";

const membersPageSize = 20;

export async function MembersPageView({
  routeId,
  username,
  searchParams,
}: {
  routeId: "members" | "member";
  username?: string;
  searchParams: Promise<Search>;
}) {
  const address = await requestAddress();
  const full = new URL(address, host.bases.web);
  const search = await searchParams;

  const result = await guardedRead(address, async () => {
    const access = await gate(routeId);
    if (access.kind === "notice") return { kind: "notice" } as const;

    const [namespace, discovery] = await Promise.all([
      pageNamespace(),
      readDiscovery(),
    ]);
    if (namespace.kind === "personal") return { kind: "personal" } as const;

    const { released, restrictedTo } = frameAvailability(discovery, namespace);
    const availableRoles = releasedRoles(host.roles, released).map(
      ({ id }) => id,
    );
    const query = membersQuery(search, availableRoles);
    const canManageAgents = namespace.permissions.has("manage_agents");
    const shouldReadAgents =
      isReleased("my_agents", released) ||
      (canManageAgents && isReleased("agent_registry", released));

    const [roster, requestedPerson, agentsBySponsor] = await Promise.all([
      readPeoplePage(namespace.id, namespace.slug, query, membersPageSize),
      username
        ? readMemberByUsername(namespace.slug, username)
        : Promise.resolve(undefined),
      shouldReadAgents
        ? readSponsoredAgents(namespace.slug, canManageAgents)
        : Promise.resolve(new Map()),
    ]);

    if (username && !requestedPerson) return { kind: "missing" } as const;

    const selectedPerson =
      requestedPerson ??
      (username
        ? roster.items.find((person) => person.username === username)
        : undefined);
    const hostRoles = { ...roster.hostRoles };
    if (
      selectedPerson &&
      !selectedPerson.removed_at &&
      host.roleAdapter &&
      !Object.hasOwn(hostRoles, selectedPerson.id)
    ) {
      Object.assign(
        hostRoles,
        await host.roleAdapter.readRoles(namespace.id, [selectedPerson.id]),
      );
    }

    const ctx = slotContext(discovery, namespace, null);
    const members = roster.items.map((person) =>
      projectMember(person, agentsBySponsor, hostRoles[person.id]),
    );
    const selectedMember = selectedPerson
      ? projectMember(
          selectedPerson,
          agentsBySponsor,
          hostRoles[selectedPerson.id],
        )
      : undefined;

    const memberRowEnd = Object.fromEntries(
      members.flatMap((person) => {
        const end = host.slots.memberRowEnd?.(ctx, {
          id: person.id,
          username: person.username,
          name: person.name,
        });
        return end != null ? [[person.id, end]] : [];
      }),
    );

    return {
      kind: "ready",
      namespace,
      released: [...released],
      restrictedTo,
      query,
      members,
      page: roster.page,
      selectedMember,
      canManage: namespace.permissions.has("manage_members"),
      canReadRegistry:
        isReleased("agent_registry", released) && canManageAgents,
      membersHeader: host.slots.membersHeader?.(ctx),
      memberRowEnd,
      membersFooter: host.slots.membersFooter?.(ctx),
    } as const;
  });

  if (result.kind === "failed")
    return (
      <SettingsReadFailure
        detail={result.detail}
        retryHref={full.href}
        sectionTitle="Members"
      />
    );
  if (result.value.kind === "notice") return <LinkNoticePage />;
  if (result.value.kind === "personal" || result.value.kind === "missing")
    notFound();

  const data = result.value;
  return (
    <>
      <DrawnNamespace id={data.namespace.id} address={address} />
      <MembersClient
        namespace={{
          id: data.namespace.id,
          slug: data.namespace.slug,
          name: data.namespace.name,
        }}
        viewerId={data.namespace.person_id ?? ""}
        roles={host.roles}
        released={data.released}
        restrictedTo={data.restrictedTo}
        webBase={host.bases.web}
        members={data.members}
        query={data.query}
        page={data.page}
        selectedMember={data.selectedMember}
        canManage={data.canManage}
        canReadRegistry={data.canReadRegistry}
        membersHeader={data.membersHeader}
        memberRowEnd={data.memberRowEnd}
        membersFooter={data.membersFooter}
      />
    </>
  );
}
