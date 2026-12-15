import "server-only";

import { cache } from "react";

import { getSpace } from "../api/objects";
import { call } from "./caller";

export const readSpace = cache((namespace: string, space: string) =>
  call(getSpace, { namespace, space }),
);
