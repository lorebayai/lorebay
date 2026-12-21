import "server-only";

import { cache } from "react";

import { getSpace } from "../api/objects";
import { call, WebApiError } from "./caller";

export const readSpace = cache(async (namespace: string, space: string) => {
  const record = await call(getSpace, { namespace, space });
  if (!("caller_person" in record))
    throw new WebApiError(404, "not_found.generic", "problem");
  return record;
});
