import { z } from "zod";

import { getUnseenCards, listFeed } from "../../api/catch-up";
import { liveSlug } from "../../live/scope";
import { call, WebApiError } from "../../server/caller";
import type { Search } from "./query-values";

const kinds = {
  results: "Results",
  answers: "Answers",
  knowledge: "Knowledge",
  people_and_live_views: "People and live views",
};

export const feedFilters = z.object({
  space: liveSlug.optional(),
  agent: z.uuid().optional(),
  person: z.uuid().optional(),
  kind: z
    .string()
    .optional()
    .transform((value) =>
      [
        ...new Set(
          value?.split(",").filter((kind) => Object.hasOwn(kinds, kind)),
        ),
      ].sort(),
    ),
});

export type FeedFilters = z.output<typeof feedFilters>;
export type FeedScope = FeedFilters & { namespace: string };

export function feedQuery(search: Search, space?: string): FeedFilters {
  return feedFilters.parse({
    space: space ?? liveSlug.safeParse(search.space).data,
    agent: z.uuid().safeParse(search.agent).data,
    person: z.uuid().safeParse(search.person).data,
    kind: typeof search.kind === "string" ? search.kind : undefined,
  });
}

export function readEarlier(scope: FeedScope, cursor?: string) {
  return call(listFeed, { ...scope, limit: 25, cursor });
}

export async function readUnseen(
  scope: FeedScope,
  limit: number,
  cursor?: string,
) {
  for (let attempt = 0; attempt < 2; attempt++) {
    const { items, as_of, next_cursor, more } = await call(getUnseenCards, {
      ...scope,
      limit,
      cursor,
      mutes: "apply",
    });
    const cards = items.map(({ id }) => id);
    const hydrated = cards.length
      ? (await call(listFeed, { ...scope, cards, limit: cards.length })).items
      : [];
    const exact = new Map(hydrated.map((card) => [card.id, card]));
    if (
      exact.size === items.length &&
      items.every(
        ({ id, newest_at }) => exact.get(id)?.newest_at === newest_at,
      ) &&
      hydrated.every(
        (card) => !card.requested_ids?.some((id) => id !== card.id),
      )
    ) {
      return {
        items: hydrated.map((card) => ({ ...card, asOf: as_of })),
        asOf: as_of,
        cursor: next_cursor,
        relatedIds: more?.map(({ id }) => id) ?? [],
      };
    }
  }
  throw new WebApiError(503, "server.timeout", "problem");
}

export async function readFeed(
  scope: FeedScope,
  seen: boolean,
  activity: boolean,
) {
  const [unseen, earlier, unfiltered] = await Promise.all([
    seen ? readUnseen(scope, activity ? 25 : 50) : undefined,
    readEarlier(scope),
    scope.agent || scope.person || scope.kind.length
      ? readEarlier({
          namespace: scope.namespace,
          space: scope.space,
          kind: [],
        })
      : undefined,
  ]);
  const ids = new Set(unseen?.items.map(({ id }) => id));
  const actors = {
    person: new Map<string, string>(),
    agent: new Map<string, string>(),
  };
  for (const card of [
    ...(unseen?.items ?? []),
    ...earlier.items,
    ...(unfiltered?.items ?? []),
  ]) {
    for (const line of card.lines.flatMap((line) => [line, ...line.folded])) {
      if (line.actor)
        actors[line.actor.kind].set(line.actor.id, line.actor.name);
      const sponsor = line.actor?.sponsor;
      if (sponsor) actors.person.set(sponsor.id, sponsor.name);
    }
  }
  return {
    items: unseen?.items ?? earlier.items,
    asOf: unseen?.asOf,
    more: unseen ? (activity ? unseen.cursor : null) : earlier.next_cursor,
    relatedIds:
      !activity && unseen?.cursor && earlier.space
        ? [earlier.space.id]
        : (unseen?.relatedIds ?? []),
    earlier: seen
      ? {
          items: earlier.items.filter(({ id }) => !ids.has(id)),
          cursor: earlier.next_cursor,
        }
      : undefined,
    total: earlier.total,
    fields: [
      {
        id: "kind",
        label: "Kind",
        options: Object.entries(kinds).map(([value, label]) => ({
          value,
          label,
        })),
      },
      ...(["person", "agent"] as const).map((id) => ({
        id,
        label: id === "person" ? "Person" : "Agent",
        single: true,
        options: [...actors[id]]
          .map(([value, label]) => ({ value, label }))
          .sort((a, b) => a.label.localeCompare(b.label)),
      })),
    ],
  };
}

export type FeedData = Awaited<ReturnType<typeof readFeed>>;
