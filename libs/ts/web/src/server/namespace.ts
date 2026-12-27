import "server-only";

import { host } from "@host";
import { cookies, headers } from "next/headers";
import { notFound } from "next/navigation";
import { getTranslations } from "next-intl/server";
import { cache } from "react";
import type { z } from "zod";

import { getNamespace, listNamespaces } from "../api/namespaces";
import { isReleased, releasedSurfaces } from "../capabilities";
import type { Bases } from "../host";
import { liveSlug } from "../live/scope";
import { isReserved, matchRoute, pageRoute, routePath } from "../routes";
import { takesNamespaceQuery } from "../routes/namespace";
import {
  decodeSegment,
  relativeWebPath,
  withPageQuery,
} from "../routes/web-address";
import { namespaceName } from "../shell/namespace-name";
import {
  isPageRead,
  namespaceHeader,
  requestAddress,
  webAddress,
} from "./address";
import { readPageRoutes, redirectWithPageQuery } from "./page-routes";
import { call, WebApiError } from "./caller";
import { readDiscovery } from "./discovery";
import { endSessionOnRefusal, sessionRefusalAddress } from "./session";
import { tenantCookie } from "./session-cookie";

type Namespace = z.output<typeof listNamespaces.answer>["items"][number];

export interface PageNamespace {
  id: string;
  slug: string;
  /** As the reader's language names it. */
  name: string;
  kind: "org" | "personal";
  /** Whose own org a Personal namespace is. */
  person_name?: string;
  permissions: ReadonlySet<string>;
  /** The viewer's person in this namespace, when the server answers it. */
  person_id?: string;
}

/** Reads the viewer's full namespace list once for this request. */
export const readNamespaces = cache(() =>
  collectNamespaces((input) => call(listNamespaces, input)),
);

export async function collectNamespaces(
  read: (
    input: z.input<typeof listNamespaces.input>,
  ) => Promise<z.output<typeof listNamespaces.answer>>,
): Promise<readonly Namespace[]> {
  const namespaces: Namespace[] = [];
  let cursor: string | undefined;
  do {
    const page = await read({ limit: 100, cursor });
    namespaces.push(...page.items);
    cursor = page.next_cursor ?? undefined;
  } while (cursor !== undefined);
  return namespaces;
}

/** Returns the personal start address when the viewer is not in the namespace. */
export async function lostNamespaceMove(lost: string): Promise<string | null> {
  return lostAddress(
    await readNamespaces(),
    lost,
    host.bases,
    namespaceSurfaces,
  );
}

async function namespaceSurfaces(): Promise<ReadonlySet<string>> {
  return releasedSurfaces(await readDiscovery());
}

async function lostAddress(
  namespaces: readonly Namespace[],
  lost: string,
  bases: Bases,
  readSurfaces: () => Promise<ReadonlySet<string>>,
): Promise<string | null> {
  if (namespaces.some(({ id }) => id === lost)) return null;

  const personal = namespaces.find(({ kind }) => kind === "personal");
  if (!personal) return null;

  const released = await readSurfaces();
  const start = isReleased("home", released)
    ? "home"
    : isReleased("inbox", released)
      ? "inbox"
      : "start";
  const address = webAddress(bases, routePath(start));
  address.searchParams.set("namespace", personal.slug);
  address.searchParams.set("notice", "lost");
  address.searchParams.set("org", lost);
  return address.href;
}

type NamespaceResolution =
  | { kind: "current"; namespace: PageNamespace; moved?: true }
  /** `asked` is this namespace under the address asked for, where only that changed. */
  | { kind: "move"; address: string; asked?: PageNamespace }
  | { kind: "unknown"; coreDenied?: true };

/** The page's address with `former` replaced, if its first segment or `?namespace=` holds it. */
function renamedAddress(
  bases: Bases,
  address: string,
  former: string,
  slug: string,
): string | undefined {
  const { pathname, searchParams } = new URL(address, bases.web);
  const segments = relativeWebPath(bases.web, pathname).split("/");
  const inPath = decodeSegment(segments[1] ?? "") === former;
  const inQuery = searchParams.get("namespace") === former;
  // A redirect that changes nothing loops, as for a server's route that names it deeper.
  if (!inPath && !inQuery) return;
  if (inPath) segments[1] = slug;
  const target = webAddress(bases, segments.join("/"));
  if (inQuery) target.searchParams.set("namespace", slug);
  return withPageQuery(bases.web, target.href, searchParams);
}

function isPersonalSettingsPath(base: string, address: string): boolean {
  const path = relativeWebPath(base, new URL(address, base).pathname);
  return path === "/settings" || path.startsWith("/settings/");
}

function isShortLinkPath(base: string, address: string): boolean {
  const path = relativeWebPath(base, new URL(address, base).pathname);
  const match = matchRoute(path);
  return match !== null && pageRoute(match.id)?.surface === "short_links";
}

function defaultNamespaceSlug(
  namespaces: readonly Namespace[],
  currentId?: string,
): string | null {
  const current = namespaces.find(({ id }) => id === currentId);
  const orgs = namespaces.filter(({ kind }) => kind === "org");
  const fallback =
    orgs.length === 1
      ? orgs[0]
      : namespaces.find(({ kind }) => kind === "personal");
  return (current ?? fallback)?.slug ?? null;
}

export async function resolveNamespace(
  {
    address,
    bases,
    currentId,
    requested,
  }: {
    address: string;
    bases: Bases;
    currentId?: string;
    requested: string | null;
  },
  {
    list,
    read,
    surfaces,
  }: {
    list: () => Promise<readonly Namespace[]>;
    read: (slug: string) => Promise<z.output<typeof getNamespace.answer>>;
    surfaces: () => Promise<ReadonlySet<string>>;
  },
): Promise<NamespaceResolution> {
  const personalSettings = isPersonalSettingsPath(bases.web, address);
  let pendingList: Promise<readonly Namespace[]> | undefined;
  const listOnce = () => (pendingList ??= list());
  function isTransientListError(error: unknown, coreDenied?: true): boolean {
    return (
      Boolean(coreDenied) &&
      error instanceof WebApiError &&
      !sessionRefusalAddress(bases, error, address) &&
      (error.kind !== "problem" || error.status >= 500 || error.status === 429)
    );
  }
  async function unknownNamespace(
    coreDenied?: true,
  ): Promise<NamespaceResolution> {
    const unknown: NamespaceResolution = coreDenied
      ? { kind: "unknown", coreDenied }
      : { kind: "unknown" };
    if (!currentId || personalSettings) return unknown;
    try {
      const move = await lostAddress(
        await listOnce(),
        currentId,
        bases,
        surfaces,
      );
      return move ? { kind: "move", address: move } : unknown;
    } catch (error) {
      if (isTransientListError(error, coreDenied)) return unknown;
      throw error;
    }
  }
  async function readOrUnknown(
    target: string,
    allowFallback: boolean,
  ): Promise<NamespaceResolution> {
    try {
      const record = await read(target);
      const namespace = { ...record, permissions: new Set(record.permissions) };
      // The server also answers to a slug the namespace had before.
      if (allowFallback && requested !== null && requested !== namespace.slug) {
        const moved = renamedAddress(bases, address, requested, namespace.slug);
        if (moved) {
          const asked = { ...namespace, slug: requested };
          return { kind: "move", address: moved, asked };
        }
      }
      return { kind: "current", namespace };
    } catch (error) {
      if (error instanceof WebApiError && error.code === "not_found.generic") {
        const coreDenied =
          error.kind === "problem" && error.status === 404 ? true : undefined;
        if (allowFallback && personalSettings) {
          let namespaces: readonly Namespace[];
          try {
            namespaces = await listOnce();
          } catch (listError) {
            if (isTransientListError(listError, coreDenied))
              return coreDenied
                ? { kind: "unknown", coreDenied }
                : { kind: "unknown" };
            throw listError;
          }
          const fallback = defaultNamespaceSlug(namespaces, currentId);
          // Only losing the org this browser drew last opens another, and the address then names it.
          if (
            currentId &&
            !namespaces.some(({ id }) => id === currentId) &&
            fallback &&
            fallback !== target
          ) {
            const moved = renamedAddress(bases, address, target, fallback);
            if (moved) return { kind: "move", address: moved };
          }
          return coreDenied
            ? { kind: "unknown", coreDenied }
            : { kind: "unknown" };
        }
        return unknownNamespace(coreDenied);
      }
      throw error;
    }
  }
  if (requested === null) {
    const namespaces = await listOnce();
    const current = namespaces.find(({ id }) => id === currentId);
    // A short link's token names its organization, so a lost one must not move the tab first.
    if (
      !current &&
      currentId &&
      !personalSettings &&
      !isShortLinkPath(bases.web, address)
    ) {
      const move = await lostAddress(namespaces, currentId, bases, surfaces);
      if (move) return { kind: "move", address: move };
    }

    const slug = defaultNamespaceSlug(namespaces, currentId);
    if (!slug) return { kind: "unknown" };
    return readOrUnknown(slug, false);
  }
  if (!liveSlug.safeParse(requested).success || isReserved(requested)) {
    return unknownNamespace();
  }
  return readOrUnknown(requested, true);
}

export const readNamespaceResolution = cache(async () => {
  const [incoming, cookieStore, address] = await Promise.all([
    headers(),
    cookies(),
    requestAddress(),
  ]);
  const candidate = incoming.get(namespaceHeader);
  const result = await resolveNamespace(
    {
      address,
      bases: host.bases,
      currentId: cookieStore.get(tenantCookie)?.value,
      requested: candidate === null ? null : decodeURIComponent(candidate),
    },
    {
      list: readNamespaces,
      read: async (namespace) => {
        const [t, record] = await Promise.all([
          getTranslations(),
          call(getNamespace, { namespace }),
        ]);
        return { ...record, name: namespaceName(t, record) };
      },
      surfaces: namespaceSurfaces,
    },
  );
  // The address must name the namespace, or a later read of it could draw another tab's.
  if (candidate === null && result.kind === "current") {
    const { pathname, search } = new URL(address, host.bases.web);
    const path = relativeWebPath(host.bases.web, pathname);
    const pages = readPageRoutes();
    if (takesNamespaceQuery(matchRoute(path, pages), pages)) {
      const completed = webAddress(host.bases, path);
      // Kept whole: the redirect drops some names that the address doesn't already hold.
      completed.search = search;
      completed.searchParams.set("namespace", result.namespace.slug);
      return { kind: "move" as const, address: completed.href };
    }
  }
  // An open tab keeps its old address for now: redirected, it would drop what is typed in it.
  if (
    result.kind === "move" &&
    result.asked &&
    result.asked.slug.toLowerCase() !== result.asked.id &&
    isPageRead(incoming)
  )
    return {
      kind: "current" as const,
      namespace: result.asked,
      moved: true as const,
    };
  return result;
});

/** Resolves the page's namespace and its permissions before namespace-scoped reads. */
export const pageNamespace = cache(async (): Promise<PageNamespace> => {
  const result = await readNamespaceResolution().catch(
    async (error: unknown) => {
      const address = await requestAddress();
      endSessionOnRefusal(error, address);
      throw error;
    },
  );
  if (result.kind === "move")
    redirectWithPageQuery(
      host.bases.web,
      result.address,
      await requestAddress(),
    );
  if (result.kind === "unknown") notFound();
  return result.namespace;
});
