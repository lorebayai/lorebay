import { host } from "@host";
import { notFound, redirect } from "next/navigation";
import { getLocale } from "next-intl/server";

import { isReleased } from "../../capabilities";
import { routePath } from "../../routes";
import { requestAddress, webAddress } from "../../server/address";
import { coreRoles } from "../../server/core-roles";
import { readDiscovery } from "../../server/discovery";
import { frameAvailability } from "../../server/frame-counts";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import { endSessionOnRefusal } from "../../server/session";
import { SettingsReadFailure } from "../../shell/settings-section";
import { slotContext } from "../../slots";
import type { SponsoredAgent } from "../../views/people/members/model";
import { DrawnNamespace } from "../layouts/current-namespace";
import LinkNoticePage from "./link-notice";
import { MembersClient } from "./members-client";
import { membersQuery, membersSearch } from "./members-query";
import {
  isCoreRole,
  projectMember,
  readHostMembersPage,
  readMemberById,
  readMemberByUsername,
  readPeoplePage,
  readSponsoredAgents,
  type RosterPerson,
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
  const adapter = host.roleAdapter;
  const locale = await getLocale();
  const roles = adapter ? host.roles(locale) : coreRoles(locale);

  const result = await guardedRead(address, async () => {
    const access = await gate(routeId);
    if (access.kind === "notice") return { kind: "notice" } as const;

    const [namespace, discovery] = await Promise.all([
      pageNamespace(),
      readDiscovery(),
    ]);
    if (namespace.kind === "personal") return { kind: "personal" } as const;

    const { released, restrictedTo } = frameAvailability(
      discovery,
      namespace,
      locale,
    );
    const query = membersQuery(
      search,
      roles.map(({ id }) => id),
    );
    const listMembers = query.former
      ? undefined
      : adapter?.listMembers?.bind(adapter);
    if (!listMembers && !isCoreRole(query.role)) query.role = undefined;
    const canManageAgents = namespace.permissions.has("manage_agents");
    const canReadRegistry =
      canManageAgents && isReleased("agent_registry", released);

    const [roster, agentsBySponsor] = await Promise.all([
      listMembers
        ? readHostMembersPage(
            listMembers,
            namespace.slug,
            query,
            membersPageSize,
          )
        : readPeoplePage(namespace.slug, query, membersPageSize),
      canReadRegistry
        ? readSponsoredAgents(namespace.slug).catch((error: unknown) => {
            endSessionOnRefusal(error, address);
            return new Map<string, SponsoredAgent[]>();
          })
        : Promise.resolve(new Map<string, SponsoredAgent[]>()),
    ]);

    const personId =
      typeof search.person === "string" && search.person
        ? search.person
        : undefined;
    let selectedPerson: RosterPerson | undefined;
    if (username) {
      if (personId) {
        const byId =
          roster.items.find((person) => person.id === personId) ??
          (await readMemberById(namespace.slug, personId));
        if (!byId) return { kind: "missing" } as const;
        if (byId.username !== username) {
          const nextPath = routePath("member", {
            namespace: namespace.slug,
            username: byId.username,
          });
          const nextUrl = webAddress(host.bases, nextPath);
          nextUrl.search = membersSearch(query).toString();
          return { kind: "redirect", href: nextUrl.href } as const;
        }
        selectedPerson = byId;
      } else {
        selectedPerson =
          roster.items.find((person) => person.username === username) ??
          (await readMemberByUsername(namespace.slug, username));
        if (!selectedPerson) {
          const renamed = await readMemberById(namespace.slug, username).catch(
            (error: unknown) => {
              endSessionOnRefusal(error, address);
              return undefined;
            },
          );
          if (renamed && renamed.username !== username) {
            const nextPath = routePath("member", {
              namespace: namespace.slug,
              username: renamed.username,
            });
            const nextUrl = webAddress(host.bases, nextPath);
            nextUrl.search = membersSearch(query).toString();
            return { kind: "redirect", href: nextUrl.href } as const;
          }
          return { kind: "missing" } as const;
        }
      }
    }

    const people = selectedPerson
      ? [...roster.items, selectedPerson]
      : roster.items;
    const ids = [
      ...new Set(
        people.flatMap(({ id, hostRoleId }) =>
          hostRoleId === undefined ? [id] : [],
        ),
      ),
    ];
    const hostRoles: Record<string, string> =
      adapter && ids.length ? await adapter.readRoles(namespace.slug, ids) : {};
    function project(person: RosterPerson) {
      const hostRoleId = person.hostRoleId ?? hostRoles[person.id];
      return {
        ...projectMember(person, agentsBySponsor),
        ...(hostRoleId !== undefined && { hostRoleId }),
      };
    }

    const ctx = slotContext(discovery, namespace, null, locale);
    const members = roster.items.map(project);
    const selectedMember = selectedPerson ? project(selectedPerson) : undefined;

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
      canReadRegistry,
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
  if (result.value.kind === "redirect") redirect(result.value.href);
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
        roles={roles}
        hostRoleChanges={Boolean(adapter)}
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
