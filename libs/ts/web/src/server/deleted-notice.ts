import "server-only";

import { randomUUID } from "node:crypto";
import { cookies } from "next/headers";
import { z } from "zod";

import { getViewer } from "./session";
import { cookieChange } from "./session-cookie";

/** The cookie that carries one finished deletion notice to the next page its actor opens. */
export const deletedCookie = "__Host-lorebay-deleted";

const lifetime = 60;
const maxNameLength = 200;

const payloadSchema = z.object({
  id: z.string().min(1),
  name: z.string().min(1).max(maxNameLength),
  reader: z.string().min(1),
});

export interface DeletedNotice {
  readonly id: string;
  readonly name: string;
}

/** Parses the deleted-notice cookie when its format is valid. */
export function parseDeletedNotice(raw: string | undefined) {
  if (!raw || !/^[A-Za-z0-9_-]+$/u.test(raw)) return undefined;
  try {
    const parsed = payloadSchema.safeParse(
      JSON.parse(Buffer.from(raw, "base64url").toString("utf8")),
    );
    return parsed.success ? parsed.data : undefined;
  } catch {
    return undefined;
  }
}

export function clearDeletedNotice() {
  return cookieChange(deletedCookie, "", 0);
}

/** Stores a one-time deletion notice for the currently signed-in viewer. */
export async function announceDeleted(name: string): Promise<void> {
  const viewer = await getViewer();
  const trimmed = name.trim();
  if (!viewer || !trimmed) return;
  const bounded = Array.from(trimmed).slice(0, maxNameLength).join("");
  const encoded = Buffer.from(
    JSON.stringify({ id: randomUUID(), name: bounded, reader: viewer.userId }),
    "utf8",
  ).toString("base64url");
  (await cookies()).set(cookieChange(deletedCookie, encoded, lifetime));
}

/** Reads the pending deletion notice when it belongs to `reader`. */
export async function readDeletedNotice(
  reader: string,
): Promise<DeletedNotice | undefined> {
  const value = (await cookies()).get(deletedCookie)?.value;
  const parsed = parseDeletedNotice(value);
  if (!parsed || parsed.reader !== reader) return undefined;
  return { id: parsed.id, name: parsed.name };
}
