import "server-only";

import { cache } from "react";

import { getDiscovery, type Discovery } from "../api/discovery";
import { call } from "./caller";

/** Shares the server's discovery answer across reads on one request. */
export const readDiscovery = cache((): Promise<Discovery> =>
  call(getDiscovery, {}),
);
