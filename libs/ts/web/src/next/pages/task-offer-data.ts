import "server-only";

import { listMembers } from "../../api/space-members";
import { listTasks, type TaskDetail } from "../../api/tasks";
import { call, WebApiError } from "../../server/caller";
import type { PageNamespace } from "../../server/namespace";
import {
  AccountStoreUnreachable,
  endSessionOnRefusal,
} from "../../server/session";
import type { Connect } from "./connect-ai-data";
import { authorizedRole } from "./space-members-data";

export type OfferPerson = { id: string; name: string; username: string };
export type OfferTaker =
  { kind: "copy" } | { kind: "failed" } | { kind: "connect"; data: Connect };

function allowUnread(address: string, error: unknown) {
  endSessionOnRefusal(error, address);
  if (!(
    error instanceof WebApiError || error instanceof AccountStoreUnreachable
  ))
    throw error;
}

export async function readOfferPeople(
  address: string,
  scope: { namespace: string; space: string },
  reader: string,
): Promise<OfferPerson[] | undefined> {
  const people = new Map<string, OfferPerson>();
  const seen = new Set<string>();
  let cursor: string | undefined;
  try {
    do {
      const page = await call(listMembers, {
        ...scope,
        cursor,
        limit: 100,
        kind: "person",
      });
      for (const member of page.items) {
        const { person, former } = member;
        if (
          authorizedRole(member) !== "viewer" &&
          !former &&
          person.id !== reader
        )
          people.set(person.id, person);
      }
      cursor = page.next_cursor ?? undefined;
      if (cursor && seen.has(cursor)) return undefined;
      if (cursor) seen.add(cursor);
    } while (cursor);
    return [...people.values()];
  } catch (error) {
    allowUnread(address, error);
  }
}

export async function readOfferTaker(
  address: string,
  { id, slug, name, kind }: PageNamespace,
  space: TaskDetail["space"],
): Promise<OfferTaker | undefined> {
  try {
    const { prompt } = await call(listTasks, {
      namespace: id,
      space: space.id,
      limit: 20,
    });
    if (prompt?.kind === "copy") return { kind: "copy" };
    if (prompt?.kind !== "connect") return undefined;
    return {
      kind: "connect",
      data: {
        namespace: { id, slug, name, kind },
        state: { kind: "card", space },
        onlyNamespace: false,
      },
    };
  } catch (error) {
    allowUnread(address, error);
    return { kind: "failed" };
  }
}
