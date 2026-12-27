import { formats } from "@lorebay/ui/format";
import { getLocale, getTranslations } from "next-intl/server";
import type { Translate } from "@lorebay/ui/messages";
import { host } from "@host";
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
import { readFrameTimeZone } from "../../server/frame";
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
import { auditInput, auditQuery } from "./audit-query";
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

function whoChoices(
  t: Translate,
  people: readonly Person[],
): AuditFilterChoice[] {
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
        ? t("web.audit.page.duplicateName", {
            name: `\u2068${person.name}\u2069`,
            username: `\u2068${person.username}\u2069`,
          })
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
  const now = new Date();
  const locale = await getLocale();
  const query = auditQuery(search);

  const scope = await guardedRead(address, async () => {
    const access = await gate("audit_log");
    if (access.kind === "notice") return { kind: "notice" } as const;

    const namespace = await pageNamespace();
    if (namespace.kind === "personal") return { kind: "personal" } as const;

    const format = formats(locale, await readFrameTimeZone());
    return { kind: "organization", namespace, format } as const;
  });
  if (scope.kind === "failed") return <AuditLogFailure query={query} />;
  if (scope.value.kind === "notice") return <LinkNoticePage />;
  if (scope.value.kind === "personal") notFound();

  const { namespace, format } = scope.value;
  const today = format.isoDay(now);
  const filter = auditInput(query, today, format.timeZone);

  const result = await guardedRead(address, async () => {
    const [page, { navigation }, people] = await Promise.all([
      readAuditPage(namespace.id, filter, query.page),
      readNamespaceNavigation(),
      readAllPeople(namespace.id).catch((error: unknown) => {
        endSessionOnRefusal(error, address);
        return [] as Person[];
      }),
    ]);

    const t = await getTranslations();
    const peopleMap = new Map(people.map((person) => [person.id, person]));
    const events = page.items.map((item) =>
      auditEvent(t, item, {
        organization: namespace.slug,
        navigation,
        webBase: host.bases.web,
        people: peopleMap,
      }),
    );

    return {
      navigation,
      events,
      hidden: page.hidden,
      hasNext: page.hasNext,
      who: whoChoices(t, people),
    };
  });

  if (result.kind === "failed") {
    return <AuditLogFailure query={query} today={today} />;
  }

  const data = result.value;
  return (
    <>
      <DrawnNamespace id={namespace.id} address={address} />
      <AuditLogClient
        reader={namespace.person_id}
        namespace={{
          id: namespace.id,
          slug: namespace.slug,
          name: namespace.name,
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
        query={query}
        hasNext={data.hasNext}
        who={data.who}
        today={today}
      />
    </>
  );
}

export default withAreas(["agents", "audit"], AuditLogPage);
