import "server-only";

import { cache } from "react";
import type { z } from "zod";

import { listSessions, type SessionDevice } from "../api/accounts";
import { call } from "./caller";

/** Pages through every recorded session device until `next_cursor` is null. */
export async function collectSessionDevices(
  read: (
    input: z.input<typeof listSessions.input>,
  ) => Promise<z.output<typeof listSessions.answer>>,
): Promise<readonly SessionDevice[]> {
  const devices: SessionDevice[] = [];
  let cursor: string | undefined;
  do {
    const page = await read({ limit: 100, cursor });
    devices.push(...page.items);
    cursor = page.next_cursor ?? undefined;
  } while (cursor !== undefined);
  return devices;
}

export const readSessionDevices = cache(() =>
  collectSessionDevices((input) => call(listSessions, input)),
);
