import "server-only";

import { headers } from "next/headers";
import { cache } from "react";

import { getSpace } from "../api/objects";
import { isPageRead } from "./address";
import { call, WebApiError } from "./caller";

export const readDirectorySpace = cache((namespace: string, space: string) =>
  call(getSpace, { namespace, space }),
);

// An open tab keeps a former address for now: redirected, it would drop what is typed in it.
async function asAsked<T extends { id: string; slug: string }>(
  record: T,
  asked: string,
) {
  const former = asked !== record.slug && asked.toLowerCase() !== record.id;
  return former && isPageRead(await headers())
    ? { ...record, slug: asked, moved: true }
    : record;
}

export const readSpace = cache(async (namespace: string, space: string) => {
  const record = await readDirectorySpace(namespace, space);
  if (!("caller_person" in record))
    throw new WebApiError(404, "not_found.generic", "problem");
  return asAsked(record, space);
});

export function isBareSpaceRoute(
  id: string | undefined,
  query: URLSearchParams,
) {
  return id === "space" && !query.has("request");
}

export async function readSpaceAddress(
  namespace: string,
  space: string,
  orJoinable: boolean,
) {
  if (!orJoinable) return readSpace(namespace, space);
  const record = await readDirectorySpace(namespace, space);
  if ("caller_person" in record || "joinable" in record)
    return asAsked(record, space);
  throw new WebApiError(404, "not_found.generic", "problem");
}
