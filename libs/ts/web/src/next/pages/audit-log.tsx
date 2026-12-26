import { host } from "@host";
import { getTranslations } from "next-intl/server";
import { notFound } from "next/navigation";
import { pageTitleMetadata } from "../page-metadata";

import {
  listAuditEvents,
  type AuditHiddenCounts,
  type AuditItem,
} from "../../api/audit";
import type { Person } from "../../api/people";
import { requestAddress } from "../../server/address";
import { call } from "../../server/caller";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import { readNamespaceNavigation } from "../../server/namespace-navigation";
import { readAllPeople } from "../../server/people-data";
import { endSessionOnRefusal } from "../../server/session";
import type { AuditFilterChoice } from "../../views/people/audit-log/model";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import { AuditLogClient, AuditLogFailure } from "./audit-log-client";
import { auditEvent } from "./audit-projection";
import { auditInput, auditQuery, type AuditQuery } from "./audit-query";
import { auditKinds, setupLinkGivenKind } from "./audit-words";
import LinkNoticePage from "./link-notice";
import type { Search } from "./query-values";
import { guardedRead } from "./read-guard";

export const generateMetadata = pageTitleMetadata("audit_log");

const auditPageSize = 50;
const maxAuditPage = 100;

async function readAuditPage(
  namespace: string,
  filter: ReturnType<typeof auditInput>,
  page: number,
): Promise<{
  items: AuditItem[];
  hasNext: boolean;
  hidden?: AuditHiddenCounts;
}> {
  const start = (page - 1) * auditPageSize;
  const end = page * auditPageSize;
  const targetOffset = page < maxAuditPage ? end + 1 : end;
  const items: AuditItem[] = [];
  let hidden: AuditHiddenCounts | undefined;
  let cursor: string | undefined;
  let offset = 0;

  for (;;) {
    const answer = await call(listAuditEvents, {
      namespace,
      ...filter,
      limit: 100,
      ...(cursor !== undefined ? { cursor } : {}),
    });
    if (hidden === undefined && answer.hidden) {
      hidden = answer.hidden;
    }
    const from = Math.max(0, start - offset);
    const to = Math.max(from, Math.min(answer.items.length, end - offset));
    if (to > from) items.push(...answer.items.slice(from, to));
    offset += answer.items.length;
    cursor = answer.next_cursor ?? undefined;
    if (
      offset >= targetOffset ||
      cursor === undefined ||
      answer.items.length === 0
    ) {
      break;
    }
  }

  const hasNext = page < maxAuditPage && offset > end;
  return { items, hasNext, ...(hidden ? { hidden } : {}) };
}

function whoChoices(people: readonly Person[]): AuditFilterChoice[] {
  const byUsername = new Map<string, Person>();
  for (const person of people) {
    const existing = byUsername.get(person.username);
    if (!existing || (existing.removed_at && !person.removed_at)) {
      byUsername.set(person.username, person);
    }
  }
  const unique = [...byUsername.values()];
  const nameCounts = new Map<string, number>();
  for (const person of unique) {
    nameCounts.set(person.name, (nameCounts.get(person.name) ?? 0) + 1);
  }
  return unique.map((person) => ({
    value: person.username,
    label:
      (nameCounts.get(person.name) ?? 0) > 1
        ? `${person.name} (${person.username})`
        : person.name,
  }));
}

async function AuditLogPage({
  searchParams,
}: {
  searchParams: Promise<Search>;
}) {
  const address = await requestAddress();
  const search = await searchParams;
  const today = new Date().toISOString().slice(0, 10);

  const result = await guardedRead(address, async () => {
    const access = await gate("audit_log");
    if (access.kind === "notice") return { kind: "notice" } as const;

    const namespace = await pageNamespace();
    if (namespace.kind === "personal") return { kind: "personal" } as const;

    const query: AuditQuery = auditQuery(search);
    const filter = auditInput(query, today);

    const [page, { navigation }, people, t] = await Promise.all([
      readAuditPage(namespace.slug, filter, query.page),
      readNamespaceNavigation(),
      readAllPeople(namespace.slug).catch((error: unknown) => {
        endSessionOnRefusal(error, address);
        return [] as Person[];
      }),
      getTranslations(),
    ]);

    const setupLinkGiven = t("web.audit.action.setupLinkGiven");
    const peopleMap = new Map(people.map((person) => [person.id, person]));
    const events = page.items.map((item) =>
      auditEvent(item, {
        organization: namespace.slug,
        navigation,
        webBase: host.bases.web,
        people: peopleMap,
        setupLinkGiven,
      }),
    );

    return {
      kind: "ready",
      namespace,
      navigation,
      query,
      events,
      hidden: page.hidden,
      hasNext: page.hasNext,
      who: whoChoices(people),
      what: [
        ...auditKinds,
        { value: setupLinkGivenKind, label: setupLinkGiven },
      ],
    } as const;
  });

  if (result.kind === "failed") {
    return <AuditLogFailure query={auditQuery(search)} today={today} />;
  }
  if (result.value.kind === "notice") return <LinkNoticePage />;
  if (result.value.kind === "personal") notFound();

  const data = result.value;
  return (
    <>
      <DrawnNamespace id={data.namespace.id} address={address} />
      <AuditLogClient
        namespace={{
          id: data.namespace.id,
          slug: data.namespace.slug,
          name: data.namespace.name,
        }}
        released={[...data.navigation.released]}
        permissions={[...(data.navigation.permissions ?? [])]}
        restrictedTo={
          data.navigation.restrictedTo
            ? [...data.navigation.restrictedTo]
            : null
        }
        spaces={data.navigation.spaces ?? []}
        webBase={host.bases.web}
        events={data.events}
        hidden={data.hidden}
        query={data.query}
        hasNext={data.hasNext}
        who={data.who}
        what={data.what}
        today={today}
      />
    </>
  );
}

export default withAreas(["agents", "audit"], AuditLogPage);
