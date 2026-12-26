import "server-only";

import { headers } from "next/headers";
import { cache } from "react";
import type { z } from "zod";

import { getAppearance } from "../api/accounts";
import { call, WebApiError } from "./caller";
import { getViewer } from "./session";

export const appearanceHeader = "x-lorebay-appearance";

export type AppearanceSnapshot =
  | { viewerId: string; appearance: z.output<typeof getAppearance.answer> }
  | {
      viewerId: string;
      refusal: Pick<WebApiError, "status" | "code" | "kind">;
    };

export const readAppearance = cache(async () => {
  const header = (await headers()).get(appearanceHeader);
  if (header) {
    const snapshot = JSON.parse(
      decodeURIComponent(header),
    ) as AppearanceSnapshot;
    if (snapshot.viewerId === (await getViewer())?.userId) {
      if ("appearance" in snapshot) return snapshot.appearance;
      const { status, code, kind } = snapshot.refusal;
      throw new WebApiError(status, code, kind);
    }
  }
  return call(getAppearance, {});
});
