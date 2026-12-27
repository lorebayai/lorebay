import { z } from "zod";

import { getAgent } from "../../api/agents";
import { getNamespace } from "../../api/namespaces";
import { listPeople } from "../../api/people";

import {
  getCardStates,
  getUnseenCards,
  listFeed,
  type FeedCard,
} from "../../api/catch-up";
import { liveSlug } from "../../live/scope";
import { call, WebApiError } from "../../server/caller";
import { getConfig } from "../../server/config";
import { readAllSpaces } from "../../server/frame";
import { walkMembers } from "../../server/people-data";
import { feedUnseenLimit } from "../../web-settings";
import type { Search } from "./query-values";

export const kindValues = [
  "goal_updates",
  "results",
  "answers",
  "knowledge",
  "people_and_live_views",
] as const;

export const feedFilters = z.object({
  space: liveSlug.optional(),
  agent: z.uuid().optional(),
  person: z.uuid().optional(),
  kind: z
    .union([z.string(), z.array(z.string()).min(1)])
    .optional()
    .transform((value) =>
      [
        ...new Set(
          (value === undefined ? [] : [value].flat()).flatMap((part) =>
            part.split(","),
          ),
        ),
      ].sort(),
    )
    .pipe(z.array(z.enum(kindValues))),
});

export type FeedFilters = Omit<z.output<typeof feedFilters>, "kind"> & {
  kind: string[];
};
export type FeedScope = FeedFilters & { namespace: string };
export type FeedPage = {
  items: FeedCard[];
  cursor: string | null;
  asOf?: string;
};
type Actor = NonNullable<FeedCard["lines"][number]["actor"]>;
export type ActorSource = {
  spaceId: string;
  actors: (Actor & { username?: string })[];
}[];
type RetainedCard = {
  card: FeedCard;
  unseen: string[];
  hasUnseen: boolean;
  markId?: string;
};
export type RetainedRead = { items: RetainedCard[]; asOf?: string };

export function feedQuery(
  search: Search,
  space?: string,
): FeedFilters | undefined {
  if (search.goal !== undefined) return;
  const result = feedFilters.safeParse({
    space: search.space,
    agent: search.agent,
    person: search.person,
    kind: search.kind,
  });
  if (
    !result.success ||
    (space && result.data.space && result.data.space !== space)
  )
    return;
  return { ...result.data, space: space ?? result.data.space };
}

function readList(scope: FeedScope, cursor?: string) {
  return call(listFeed, { ...scope, limit: 25, cursor });
}

export async function readRetained(
  scope: FeedScope,
  cards: string[],
  seen: boolean,
): Promise<RetainedRead> {
  // Cards first: a change that lands between the two reads then still counts as unseen.
  const page = await call(listFeed, { ...scope, cards, limit: cards.length });
  const states = seen
    ? await call(getCardStates, {
        namespace: scope.namespace,
        cards,
        mutes: "apply",
      })
    : undefined;
  const unseen = new Map(
    states?.items.map(({ id, unseen_changes }) => [id, unseen_changes]),
  );
  const narrowed = Boolean(scope.agent || scope.person || scope.kind.length);
  const items = page.items.flatMap((card) => {
    const ids = card.requested_ids ?? [card.id];
    if (seen && !ids.some((id) => unseen.has(id))) return [];
    const displayed = new Set(card.lines.flatMap((line) => line.changes));
    // Card states are unfiltered, so their mark must cover only displayed changes.
    const markId = ids.find((id) => {
      const covered = unseen.get(id);
      return (
        covered?.length && covered.every((change) => displayed.has(change))
      );
    });
    const changed = ids.flatMap((id) => unseen.get(id) ?? []);
    // Under a filter, a card's unseen changes may all be ones it hides.
    const hasUnseen = narrowed
      ? changed.some((id) => displayed.has(id))
      : changed.length > 0;
    return [{ card, unseen: changed, hasUnseen, markId }];
  });
  return { items, asOf: states?.as_of };
}

async function seenItems(scope: FeedScope, items: FeedCard[]) {
  if (!items.length) return items;
  const { items: states } = await readRetained(
    scope,
    items.map(({ id }) => id),
    true,
  );
  return states.flatMap(({ card, hasUnseen }) => (hasUnseen ? [] : [card]));
}

export async function readEarlier(
  scope: FeedScope,
  cursor: string,
  history: boolean,
): Promise<FeedPage> {
  let next: string | null = cursor;
  do {
    const page = await readList(scope, next);
    const items = history ? await seenItems(scope, page.items) : page.items;
    next = page.next_cursor;
    if (items.length) return { items, cursor: next };
  } while (next);
  return { items: [], cursor: null };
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
        items: hydrated,
        asOf: as_of,
        cursor: next_cursor,
        relatedIds: more?.map(({ id }) => id) ?? [],
      };
    }
  }
  throw new WebApiError(503, "server.timeout", "problem");
}

async function spaceActors(
  namespace: string,
  space: { id: string; slug: string },
  views: boolean[],
): Promise<ActorSource[number]> {
  const groups = await Promise.all(
    views.map((former) => walkMembers(namespace, space.id, former)),
  ).catch((error: unknown) => {
    const refused =
      error instanceof WebApiError && [403, 404].includes(error.status);
    if (refused) return [];
    throw error;
  });
  const actors = new Map<string, ActorSource[number]["actors"][number]>();
  for (const { person, agents } of groups.flat()) {
    const { id, name, username } = person;
    actors.set(id, { kind: "person", id, name, username, sponsor: null });
    for (const { agent, state } of agents)
      if (state !== "pending")
        actors.set(agent.id, {
          kind: "agent",
          id: agent.id,
          name: agent.name,
          sponsor: { id, name },
        });
  }
  return { spaceId: space.id, actors: [...actors.values()] };
}

/** Former members and removed agents too, except in Personal, as Members lists. */
export async function readActors(namespace: string, space?: string) {
  const spacesAtOnce = getConfig().lists.spacesAtOnce;
  const [{ kind }, ordinary, archived] = await Promise.all([
    call(getNamespace, { namespace }),
    readAllSpaces(namespace),
    readAllSpaces(namespace, "archived"),
  ]);
  const byId = new Map(
    [...ordinary, ...archived].map((item) => [item.id, item]),
  );
  const spaces = [...byId.values()].filter(
    ({ id, slug }) => !space || id === space || slug === space,
  );
  const views = kind === "personal" ? [false] : [false, true];
  const actors: ActorSource = [];
  for (let next = 0; next < spaces.length; next += spacesAtOnce) {
    const batch = spaces.slice(next, next + spacesAtOnce);
    actors.push(
      ...(await Promise.all(
        batch.map((item) => spaceActors(namespace, item, views)),
      )),
    );
  }
  return actors;
}

export async function readFeed(
  scope: FeedScope,
  seen: boolean,
  activity: boolean,
) {
  const unseenLimit = feedUnseenLimit(getConfig().lists.largeRows);
  const [unseen, ordinary, unfiltered] = await Promise.all([
    seen ? readUnseen(scope, activity ? 25 : unseenLimit) : undefined,
    readList(scope),
    scope.agent || scope.person || scope.kind.length
      ? readList({ namespace: scope.namespace, space: scope.space, kind: [] })
      : undefined,
  ]);
  const actorSource = [...ordinary.items, ...(unfiltered?.items ?? [])].map(
    ({ space, lines }) => ({
      spaceId: space.id,
      actors: lines.flatMap(({ actor }) => (actor ? [actor] : [])),
    }),
  );
  const present = actorSource.flatMap(({ actors }) => actors);
  const [selectedAgent, selectedPerson] = await Promise.all([
    scope.agent && !present.some(({ id }) => id === scope.agent)
      ? call(getAgent, {
          namespace: scope.namespace,
          agent: scope.agent,
        }).catch(() => undefined)
      : undefined,
    scope.person &&
    !present.some(
      ({ id, sponsor }) => id === scope.person || sponsor?.id === scope.person,
    )
      ? call(listPeople, {
          namespace: scope.namespace,
          person_id: [scope.person],
          limit: 1,
        })
          .then(({ items }) => items[0])
          .catch(() => undefined)
      : undefined,
  ]);
  if (selectedAgent)
    actorSource.push({
      spaceId: ordinary.space?.id ?? "",
      actors: [
        {
          kind: "agent",
          id: selectedAgent.id,
          name: selectedAgent.name,
          sponsor: selectedAgent.sponsor_name
            ? { id: selectedAgent.sponsor, name: selectedAgent.sponsor_name }
            : null,
        },
      ],
    });
  if (selectedPerson)
    actorSource.push({
      spaceId: ordinary.space?.id ?? "",
      actors: [
        {
          kind: "person",
          id: selectedPerson.id,
          name: selectedPerson.name,
          sponsor: null,
        },
      ],
    });
  const ids = new Set(unseen?.items.map(({ id }) => id));
  const history = unseen
    ? await seenItems(
        scope,
        ordinary.items.filter(({ id }) => !ids.has(id)),
      )
    : [];
  return {
    items: unseen?.items ?? ordinary.items,
    spaceId: ordinary.space?.id,
    asOf: unseen?.asOf,
    cursor: unseen ? (activity ? unseen.cursor : null) : ordinary.next_cursor,
    relatedIds:
      !activity && unseen?.cursor && ordinary.space
        ? [ordinary.space.id]
        : (unseen?.relatedIds ?? []),
    earlier: seen
      ? { items: history, cursor: ordinary.next_cursor }
      : undefined,
    total: ordinary.total,
    kinds: kindValues.map((value) => ({ value })),
    actorSource,
  };
}

export type FeedData = Awaited<ReturnType<typeof readFeed>>;
