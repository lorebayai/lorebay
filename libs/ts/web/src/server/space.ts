import "server-only";

import { cache } from "react";

import { getSpace } from "../api/objects";
import { call, WebApiError } from "./caller";

export const readDirectorySpace = cache((namespace: string, space: string) =>
  call(getSpace, { namespace, space }),
);

export const readSpace = cache(async (namespace: string, space: string) => {
  const record = await readDirectorySpace(namespace, space);
  if (!("caller_person" in record))
    throw new WebApiError(404, "not_found.generic", "problem");
  return record;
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
  bare: boolean,
) {
  if (!bare) return readSpace(namespace, space);
  const record = await readDirectorySpace(namespace, space);
  if ("caller_person" in record || "joinable" in record) return record;
  throw new WebApiError(404, "not_found.generic", "problem");
}
