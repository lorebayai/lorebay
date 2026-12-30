import { host } from "@host";
import { notFound, redirect } from "next/navigation";
import { getLocale, getTranslations } from "next-intl/server";

import { isReleased } from "../../capabilities";
import { routePath } from "../../routes";
import { requestAddress, webAddress } from "../../server/address";
import { getConfig } from "../../server/config";
import { coreRoles } from "../../server/core-roles";
import { readDiscovery } from "../../server/discovery";
import { frameAvailability } from "../../server/frame-counts";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import { endSessionOnRefusal } from "../../server/session";
import { SettingsReadFailure } from "../../shell/settings-section";
import { filled, slotContext } from "../../slots";
import { DrawnNamespace } from "../layouts/current-namespace";
import LinkNoticePage from "./link-notice";
import { MembersClient } from "./members-client";
import { membersQuery, membersSearch } from "./members-query";
import {
  isCoreRole,
  projectMember,
  readActivePeopleCount,
  readHostMembersPage,
  readMemberById,
  readMemberByUsername,
  readPeoplePage,
  readSponsoredAgents,
  type RosterPerson,
} from "../../server/people-data";
import type { Search } from "./query-values";
import { guardedRead } from "./read-guard";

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
    const requested = membersQuery(
      search,
      roles.map(({ id }) => id),
    );
    const hostList = adapter?.listMembers?.bind(adapter);
    const hostRole = requested.role && !isCoreRole(requested.role);
    const query = {
      ...requested,
      role: !hostList && hostRole ? undefined : requested.role,
      sort: hostList ? undefined : requested.sort,
      former:
        hostList && hostRole && requested.former ? false : requested.former,
    };
    const listMembers = query.former ? undefined : hostList;
    const canManageAgents = namespace.permissions.has("manage_agents");
    const canReadRegistry =
      canManageAgents && isReleased("agent_registry", released);

    const membersPageSize = getConfig().lists.rows;
    const [roster, agentsBySponsor] = await Promise.all([
      listMembers
        ? readHostMembersPage(listMembers, namespace.id, query, membersPageSize)
        : readPeoplePage(
            namespace.id,
            hostList ? { ...query, sort: "role" } : query,
            membersPageSize,
          ),
      readSponsoredAgents(namespace.id, canReadRegistry).catch(
        (error: unknown) => {
          endSessionOnRefusal(error, address);
          return undefined;
        },
      ),
    ]);

    const resumeParam =
      typeof search.resume === "string" && search.resume.length > 0
        ? search.resume
        : undefined;
    const personId =
      typeof search.person === "string" && search.person
        ? search.person
        : undefined;
    const missingResult = () =>
      resumeParam !== undefined
        ? ({
            kind: "resume_missing",
            namespaceSlug: namespace.slug,
            resume: resumeParam,
          } as const)
        : ({ kind: "missing" } as const);
    const renameRedirect = (nextUsername: string, id: string) => {
      const nextPath = routePath("member", {
        namespace: namespace.slug,
        username: nextUsername,
      });
      const nextUrl = webAddress(host.bases, nextPath);
      const nextSearch = membersSearch(query, id);
      if (resumeParam !== undefined) nextSearch.set("resume", resumeParam);
      nextUrl.search = nextSearch.toString();
      return { kind: "redirect", href: nextUrl.href } as const;
    };
    let selectedPerson: RosterPerson | undefined;
    if (username) {
      if (personId) {
        const byId =
          roster.items.find((person) => person.id === personId) ??
          (await readMemberById(namespace.id, personId));
        if (!byId) return missingResult();
        if (byId.username !== username)
          return renameRedirect(byId.username, byId.id);
        selectedPerson = byId;
      } else {
        selectedPerson =
          roster.items.find(
            (person) => person.username === username && !person.removed_at,
          ) ?? (await readMemberByUsername(namespace.id, username));
        if (!selectedPerson) {
          const renamed = await readMemberById(namespace.id, username).catch(
            (error: unknown) => {
              endSessionOnRefusal(error, address);
              return undefined;
            },
          );
          if (renamed && renamed.username !== username)
            return renameRedirect(renamed.username, renamed.id);
          return missingResult();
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
      adapter && ids.length ? await adapter.readRoles(namespace.id, ids) : {};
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
    const activePeopleCount =
      "total" in roster.page && !query.q && !query.role && !query.former
        ? roster.page.total
        : await readActivePeopleCount(namespace.id);
    const activeAgentsCount =
      canReadRegistry && agentsBySponsor
        ? [...agentsBySponsor.values()].reduce(
            (count, agents) => count + agents.length,
            0,
          )
        : undefined;
    const memberColumns = await host.slots.memberColumns?.(
      ctx,
      [
        ...members,
        ...(selectedMember &&
        !members.some(({ id }) => id === selectedMember.id)
          ? [selectedMember]
          : []),
      ].map(({ id, username, name }) => ({ id, username, name })),
    );

    const memberRowEnd = Object.fromEntries(
      members.flatMap((person) => {
        const end = host.slots.memberRowEnd?.(ctx, {
          id: person.id,
          username: person.username,
          name: person.name,
        });
        return filled(end) ? [[person.id, end]] : [];
      }),
    );

    return {
      kind: "ready",
      accountId: access.viewer?.userId ?? "",
      namespace,
      released: [...released],
      restrictedTo,
      query,
      members,
      page: roster.page,
      hostOrdered: hostList !== undefined,
      activePeopleCount,
      activeAgentsCount,
      selectedMember,
      canManage: namespace.permissions.has("manage_members"),
      canReadRegistry,
      agentDetailsUnavailable: agentsBySponsor === undefined,
      membersHeader: host.slots.membersHeader?.(ctx),
      membersAction: host.slots.membersAction?.(ctx),
      membersWaiting: host.slots.membersWaiting?.(ctx),
      memberColumns,
      memberRowEnd,
      membersFooter: host.slots.membersFooter?.(ctx),
    } as const;
  });

  if (result.kind === "failed") {
    const t = await getTranslations();
    return (
      <SettingsReadFailure
        detail={result.detail}
        retryHref={full.href}
        sectionTitle={t("web.people.membersClient.members")}
      />
    );
  }
  if (result.value.kind === "notice") return <LinkNoticePage />;
  if (result.value.kind === "redirect") redirect(result.value.href);
  if (result.value.kind === "personal" || result.value.kind === "missing")
    notFound();
  if (result.value.kind === "resume_missing") {
    const target = webAddress(
      host.bases,
      routePath("members", { namespace: result.value.namespaceSlug }),
    );
    target.searchParams.set("resume", result.value.resume);
    redirect(target.href);
  }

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
        accountId={data.accountId}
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
        agentDetailsUnavailable={data.agentDetailsUnavailable}
        membersHeader={data.membersHeader}
        membersAction={data.membersAction}
        membersWaiting={data.membersWaiting}
        memberColumns={data.memberColumns}
        hostOrdered={data.hostOrdered}
        activePeopleCount={data.activePeopleCount}
        activeAgentsCount={data.activeAgentsCount}
        memberRowEnd={data.memberRowEnd}
        membersFooter={data.membersFooter}
      />
    </>
  );
}
