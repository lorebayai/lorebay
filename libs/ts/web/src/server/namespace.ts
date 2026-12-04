import "server-only";

import { host } from "@host";
import { cookies, headers } from "next/headers";
import { notFound, redirect } from "next/navigation";
import { cache } from "react";
import type { z } from "zod";

import { releasedSurfaces } from "../api/discovery";
import { getNamespace, listNamespaces } from "../api/tenants";
import { liveSlug } from "../live/scope";
import { isReleased } from "../release";
import { isReserved, routePath } from "../routes";
import { firstPathSegment } from "../routes/namespace";
import { namespaceHeader, requestAddress, webAddress } from "./address";
import { call, WebApiError } from "./caller";
import { readDiscovery } from "./discovery";
import { endSessionOnRefusal } from "./session";
import { tenantCookie } from "./session-cookie";

type Namespace = z.output<typeof listNamespaces.answer>["items"][number];

export interface PageNamespace {
  id: string;
  slug: string;
  name: string;
  kind: "org" | "personal";
  permissions: ReadonlySet<string>;
}

/** Reads the viewer's full namespace list once for this request. */
export const readNamespaces = cache(async (): Promise<readonly Namespace[]> => {
  const namespaces: Namespace[] = [];
  let cursor: string | undefined;
  do {
    const page = await call(listNamespaces, { limit: 100, cursor });
    namespaces.push(...page.items);
    cursor = page.next_cursor ?? undefined;
  } while (cursor !== undefined);
  return namespaces;
});

/** Returns the personal start address when the viewer no longer belongs to the namespace. */
export async function lostNamespaceMove(lost: string): Promise<string | null> {
  return lostAddress(await readNamespaces(), lost);
}

async function lostAddress(
  namespaces: readonly Namespace[],
  lost: string,
): Promise<string | null> {
  if (namespaces.some(({ id }) => id === lost)) return null;

  const personal = namespaces.find(({ kind }) => kind === "personal");
  if (!personal) return null;

  const released = releasedSurfaces(await readDiscovery());
  const start = isReleased("home", released)
    ? "home"
    : isReleased("inbox", released)
      ? "inbox"
      : "start";
  const address = webAddress(host.bases, routePath(start));
  address.searchParams.set("namespace", personal.slug);
  address.searchParams.set("notice", "lost");
  address.searchParams.set("org", lost);
  return address.href;
}

function movedAddress(path: string, from: string, to: string): string {
  const base = new URL(host.bases.web);
  const target = new URL(base.origin + path);
  const prefix = base.pathname.replace(/\/+$/, "");
  const addressPrefix = target.pathname.startsWith(`${prefix}/`) ? prefix : "";
  const localPath = target.pathname.slice(addressPrefix.length);
  const [, , ...rest] = localPath.split("/");
  if (firstPathSegment(localPath) === from) {
    target.pathname = `${addressPrefix}/${[encodeURIComponent(to), ...rest].join("/")}`;
  } else {
    target.searchParams.set("namespace", to);
  }
  target.searchParams.set("notice", "moved");
  return target.href;
}

/** Resolves the page's namespace and its permissions before namespace-scoped reads. */
export const pageNamespace = cache(async (): Promise<PageNamespace> => {
  const [incoming, cookieStore, address] = await Promise.all([
    headers(),
    cookies(),
    requestAddress(),
  ]);
  const currentId = cookieStore.get(tenantCookie)?.value;
  const list = () =>
    readNamespaces().catch((error: unknown) => {
      endSessionOnRefusal(error, address);
      throw error;
    });
  async function moveIfLost(
    namespaces: readonly Namespace[],
    id: string,
  ): Promise<void> {
    const move = await lostAddress(namespaces, id).catch((error: unknown) => {
      endSessionOnRefusal(error, address);
      throw error;
    });
    if (move) redirect(move);
  }
  async function unknownNamespace(): Promise<never> {
    if (currentId) await moveIfLost(await list(), currentId);
    notFound();
  }
  const candidate = incoming.get(namespaceHeader);
  let slug = candidate === null ? null : decodeURIComponent(candidate);
  if (slug === null) {
    const namespaces = await list();
    const current = namespaces.find(({ id }) => id === currentId);
    if (!current && currentId) await moveIfLost(namespaces, currentId);

    const orgs = namespaces.filter(({ kind }) => kind === "org");
    const fallback =
      orgs.length === 1
        ? orgs[0]
        : namespaces.find(({ kind }) => kind === "personal");
    slug = (current ?? fallback)?.slug ?? null;
    if (!slug) notFound();
  } else if (!liveSlug.safeParse(slug).success || isReserved(slug)) {
    return unknownNamespace();
  }

  const namespace = await call(getNamespace, { namespace: slug }).catch(
    async (error: unknown) => {
      endSessionOnRefusal(error, address);
      if (!(error instanceof WebApiError) || error.code !== "not_found.generic")
        throw error;
      return unknownNamespace();
    },
  );
  if (namespace.slug !== slug)
    redirect(movedAddress(address, slug, namespace.slug));
  return { ...namespace, permissions: new Set(namespace.permissions) };
});
