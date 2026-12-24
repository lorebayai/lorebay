import "server-only";

import { host } from "@host";
import { cache } from "react";

import type { Discovery } from "../api/discovery";
import { getChangedSpaces } from "../api/catch-up";
import { getInboxCounts } from "../api/notifications";
import { listRequests } from "../api/requests";
import { isReleased, releasedSurfaces } from "../capabilities";
import { pageRoute } from "../routes";
import { visibleModeEntries as filterModeEntries } from "../routes/page-navigation";
import { readPageRoutes } from "./page-routes";
import { call } from "./caller";
import type { PageNamespace } from "./namespace";

export function frameAvailability(
  discovery: Discovery,
  namespace: PageNamespace,
  locale: string,
  inboxDenied = false,
) {
  const released = releasedSurfaces(discovery);
  const mode = personalFrameMode(discovery, namespace, locale);
  const pages = readPageRoutes();
  const entries = visibleModeEntries(mode, pages) ?? null;
  const restrictedTo = inboxDenied
    ? (entries ?? Object.keys(pages)).filter((id) => id !== "inbox")
    : entries;
  const inbox =
    isReleased("inbox", released) &&
    (restrictedTo == null || restrictedTo.includes("inbox"));
  const spaces =
    isReleased("space_pages", released) &&
    (restrictedTo == null ||
      restrictedTo.includes("namespace") ||
      restrictedTo.some((id) => {
        const entry = pageRoute(id, pages);
        return (
          entry?.nav === "spaces" &&
          (entry.surface === undefined || released.has(entry.surface))
        );
      }));
  return { released, restrictedTo, inbox, spaces };
}

export const personalFrameMode = cache(
  (discovery: Discovery, namespace: PageNamespace, locale: string) =>
    host.restrictedTo?.({
      surfaces: releasedSurfaces(discovery),
      capabilities: discovery.capabilities,
      namespace,
      space: null,
      locale,
    }),
);

export function visibleModeEntries(
  mode: Parameters<typeof filterModeEntries>[0],
  pages = readPageRoutes(),
) {
  return filterModeEntries(mode, pages);
}

/** The routes open to a reader in one space: the host's limit for it, within their frame's. */
export function spaceModeEntries(
  discovery: Discovery | undefined,
  scope: {
    namespace: PageNamespace;
    space: { id: string; slug: string };
    released: ReturnType<typeof releasedSurfaces>;
    locale: string;
  },
  frameEntries: readonly string[] | null | undefined,
) {
  const entries =
    discovery &&
    visibleModeEntries(
      host.restrictedTo?.({
        namespace: scope.namespace,
        capabilities: discovery.capabilities,
        surfaces: scope.released,
        space: { id: scope.space.id, slug: scope.space.slug },
        locale: scope.locale,
      }),
    );
  return (
    entries?.filter((id) => frameEntries?.includes(id) ?? true) ?? frameEntries
  );
}

/** Whether the person's frame mode shows the route, for a read made outside a page. */
export function modeShows(
  discovery: Discovery,
  record: Omit<PageNamespace, "permissions"> & {
    permissions: readonly string[];
  },
  locale: string | null | undefined,
  id: string,
) {
  const namespace = { ...record, permissions: new Set(record.permissions) };
  const mode = personalFrameMode(discovery, namespace, locale ?? "en");
  return visibleModeEntries(mode)?.includes(id) ?? true;
}

export async function readFrameCounts(
  namespace: string,
  availability: Pick<
    ReturnType<typeof frameAvailability>,
    "inbox" | "spaces" | "released"
  >,
  checkedSpaces?: readonly string[],
) {
  const [inbox, requests, changedSpaces] = await Promise.all([
    availability.inbox ? call(getInboxCounts, { namespace }) : undefined,
    availability.inbox || availability.spaces
      ? call(listRequests, { namespace, view: "waiting", limit: 1 })
      : undefined,
    availability.spaces && isReleased("seen_state", availability.released)
      ? readChangedSpaces(namespace, checkedSpaces)
      : undefined,
  ]);
  const spaces = requests?.counts ?? {};
  return {
    unread: inbox?.unread ?? 0,
    newWork: inbox?.new_work ?? 0,
    waiting: availability.inbox
      ? (requests?.head?.total ??
        Object.values(spaces).reduce((total, count) => total + count, 0))
      : 0,
    spaces,
    ...(changedSpaces === undefined ? {} : { changedSpaces, checkedSpaces }),
  };
}

async function readChangedSpaces(
  namespace: string,
  spaces?: readonly string[],
) {
  const ids: string[] = [];
  let cursor: string | undefined;
  do {
    const page = await call(
      getChangedSpaces,
      spaces ? { namespace, spaces } : { namespace, cursor, limit: 100 },
    );
    ids.push(...page.items.map(({ id }) => id));
    cursor = spaces ? undefined : (page.next_cursor ?? undefined);
  } while (cursor !== undefined);
  return ids;
}
