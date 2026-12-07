import "server-only";

import { cache } from "react";

import { getDiscovery, type Discovery } from "../api/discovery";
import { releasedSurfaces } from "../capabilities";
import {
  projectAccountDiscovery,
  readAccountDocument,
} from "./account-document";
import { call } from "./caller";

/** Shares the server's discovery answer across reads on one request. */
export const readDiscovery = cache((): Promise<Discovery> =>
  call(getDiscovery, {}),
);

export const readAccountDiscovery = cache(async () => {
  const document = await readAccountDocument();
  return document?.discovery ?? projectAccountDiscovery(await readDiscovery());
});

export const readReleasedSurfaces = cache(async () => {
  const document = await readAccountDocument();
  return releasedSurfaces(document?.discovery ?? (await readDiscovery()));
});
