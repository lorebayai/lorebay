import { host } from "@host";
import { notFound } from "next/navigation";

import {
  listAuditEvents,
  type AuditHiddenCounts,
  type AuditItem,
} from "../../api/audit";
import type { Person } from "../../api/people";
import { requestAddress } from "../../server/address";
import { call } from "../../server/caller";
import { gate } from "../../server/gate";
import { readNamespaceNavigation } from "../../server/namespace-navigation";
import { readAllPeople } from "../../server/people-data";
import { endSessionOnRefusal } from "../../server/session";
import { SettingsReadFailure } from "../../shell/settings-section";
import type { AuditFilterChoice } from "../../views/people/audit-log/model";
import { DrawnNamespace } from "../layouts/current-namespace";
import { AuditLogClient } from "./audit-log-client";
import { auditEvent } from "./audit-projection";
import { auditInput, auditQuery, type AuditQuery } from "./audit-query";
import LinkNoticePage from "./link-notice";
import type { Search } from "./query-values";
import { guardedRead } from "./read-guard";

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
  const needMoreThanEnd = page < maxAuditPage;
  const collected: AuditItem[] = [];
  let hidden: AuditHiddenCounts | undefined;
  let cursor: string | undefined;
  let hasNextCursor = false;

  do {
    const answer = await call(listAuditEvents, {
      namespace,
      ...filter,
      limit: 100,
      ...(cursor !== undefined ? { cursor } : {}),
    });
    if (hidden === undefined && page === 1 && answer.hidden) {
      hidden = answer.hidden;
    }
    collected.push(...answer.items);
    hasNextCursor = answer.next_cursor !== null;
    cursor = answer.next_cursor ?? undefined;
    if (answer.items.length === 0) break;
  } while (
    cursor !== undefined &&
    (needMoreThanEnd ? collected.length <= end : collected.length < end)
  );

  const items = collected.slice(start, end);
  const hasNext =
    page < maxAuditPage &&
    (collected.length > end || (collected.length === end && hasNextCursor));
  return { items, hasNext, ...(hidden ? { hidden } : {}) };
}

function whoChoices(people: readonly Person[]): AuditFilterChoice[] {
  const nameCounts = new Map<string, number>();
  for (const person of people) {
    nameCounts.set(person.name, (nameCounts.get(person.name) ?? 0) + 1);
  }
  return people
    .map((person) => ({
      value: person.username,
      label:
        (nameCounts.get(person.name) ?? 0) > 1
          ? `${person.name} (${person.username})`
          : person.name,
    }))
    .sort((a, b) => a.label.localeCompare(b.label));
}

export default async function AuditLogPage({
  searchParams,
}: {
  searchParams: Promise<Search>;
}) {
  const address = await requestAddress();
  const full = new URL(address, host.bases.web);
  const search = await searchParams;
  const today = new Date().toISOString().slice(0, 10);

  const result = await guardedRead(address, async () => {
    const access = await gate("audit_log");
    if (access.kind === "notice") return { kind: "notice" } as const;

    const { namespace, navigation } = await readNamespaceNavigation();
    if (namespace.kind === "personal") return { kind: "personal" } as const;

    const query: AuditQuery = auditQuery(search);
    const filter = auditInput(query, today);

    const [page, people] = await Promise.all([
      readAuditPage(namespace.slug, filter, query.page),
      readAllPeople(namespace.slug).catch((error: unknown) => {
        endSessionOnRefusal(error, address);
        return [] as Person[];
      }),
    ]);

    const peopleMap = new Map(people.map((person) => [person.id, person]));
    const events = page.items.map((item) =>
      auditEvent(item, {
        organization: namespace.slug,
        navigation,
        webBase: host.bases.web,
        people: peopleMap,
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
    } as const;
  });

  if (result.kind === "failed") {
    return (
      <SettingsReadFailure
        detail={result.detail}
        retryHref={full.href}
        sectionTitle="Audit log"
      />
    );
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
        today={today}
      />
    </>
  );
}
