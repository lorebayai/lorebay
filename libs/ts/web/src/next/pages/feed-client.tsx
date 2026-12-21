"use client";

import { AgentMark } from "@lorebay/ui/agent-mark";
import { Link } from "@lorebay/ui/link";
import { Layers, ListTodo } from "lucide-react";
import { useRouter } from "next/navigation";
import {
  useEffect,
  useEffectEvent,
  useRef,
  useState,
  type ReactNode,
} from "react";

import type { FeedCard, SeenMark } from "../../api/catch-up";
import { isReleased } from "../../capabilities";
import {
  allowedRouteHref,
  basedRouteHref,
  followRouteLink,
  type RouteNavigation,
} from "../../shell/route-navigation";
import {
  FeedView,
  type FeedDay,
  type FeedRecord,
  type FeedViewProps,
} from "../../views/catch-up/catch-up/feed/feed-view";
import { ActivityView } from "../../views/spaces/spaces/activity/activity-view";
import type { FeedData, FeedScope } from "./feed-data";
import { useAddressQuery } from "./use-address-query";
import { usePhone } from "./use-phone";

type Card = FeedCard & { asOf?: string };
type Space = { id: string; slug: string; name: string };
type Page = { items: Card[]; cursor: string | null };
type CardState = { id: string; unseen_changes: string[] };
type Scope = FeedScope & { activity?: "1" };

function searchFor({ namespace, space, agent, person, kind, activity }: Scope) {
  const search = new URLSearchParams({ namespace });
  for (const [name, value] of Object.entries({
    space: activity ? undefined : space,
    agent,
    person,
    kind: kind.join(","),
  }))
    if (value) search.set(name, value);
  return search;
}

function recordVersion({ id, newest_at, first_at, count }: Card) {
  return `${id}/${newest_at}/${first_at}/${count.toString()}`;
}

function changeIds(card: Card) {
  return card.lines
    .flatMap((line) => [line, ...line.folded])
    .flatMap(({ changes }) => changes);
}

function mergeCards(first: readonly Card[], second: readonly Card[]) {
  const cards = new Map(second.map((card) => [card.id, card]));
  for (const card of first) cards.set(card.id, card);
  return [...cards.values()].sort(
    (a, b) =>
      b.newest_at.localeCompare(a.newest_at) || b.id.localeCompare(a.id),
  );
}

async function readPage<T>(
  base: string,
  scope: Scope,
  mode: string,
  params: Record<string, string>,
  signal?: AbortSignal,
): Promise<T> {
  const search = searchFor(scope);
  if (scope.space) search.set("space", scope.space);
  if (scope.activity) search.set("activity", scope.activity);
  search.set("mode", mode);
  for (const [key, value] of Object.entries(params)) search.set(key, value);
  const response = await fetch(`${base}/web/feed?${search.toString()}`, {
    signal,
  });
  if (!response.ok) throw new Error("Feed read failed");
  return (await response.json()) as T;
}

function project(
  card: Card,
  unseen: boolean,
  base: string,
  navigation: RouteNavigation,
  timeZone: string,
) {
  const scope = {
    namespace: navigation.namespace ?? "",
    space: card.space.slug,
  };
  const time = (at: string) =>
    new Intl.DateTimeFormat("en-US", { timeStyle: "short", timeZone }).format(
      new Date(at),
    );
  function link(record: {
    kind: string;
    short_link: string | null;
    key: string | null;
    path?: string | null;
  }) {
    const short = allowedRouteHref(
      base,
      navigation,
      record.short_link ?? undefined,
    );
    if (short) return short;
    const keyed = { ...scope, key: record.key ?? "" };
    const href =
      record.kind === "task" && record.key
        ? basedRouteHref(base, "task", keyed)
        : record.kind === "request" && record.key
          ? basedRouteHref(base, "request", keyed)
          : record.kind === "knowledge" && record.path
            ? basedRouteHref(base, "knowledge", { ...scope, path: record.path })
            : record.kind === "space"
              ? basedRouteHref(base, "space_members", scope)
              : undefined;
    return allowedRouteHref(base, navigation, href);
  }

  function lineWords(line: Card["lines"][number]) {
    const href = line.records.map(link).find(Boolean);
    return {
      id: line.changes.join(","),
      byline:
        line.actor?.kind === "agent" ? (
          <AgentMark name={line.actor.name} harness={undefined} nested />
        ) : (
          line.actor?.name
        ),
      sentence: href ? (
        <Link
          href={href}
          onClick={(event) => {
            followRouteLink(event, href, navigation.onNavigate);
          }}
        >
          {line.text}
        </Link>
      ) : (
        line.text
      ),
      figure: time(line.at),
    };
  }
  const task = card.record.kind === "task";
  return {
    id: card.id,
    spaceId: card.space.id,
    title: card.record.title,
    space: card.space.name,
    icon: task ? ListTodo : Layers,
    time: time(card.newest_at),
    unseen,
    changes: card.lines.map(lineWords),
    folds: card.lines.flatMap((line) =>
      line.folded.length
        ? [
            {
              id: line.changes.join(","),
              label: `${line.actor?.name ?? "Changes"} · ${line.folded.length.toString()} more`,
              changes: line.folded.map(lineWords),
            },
          ]
        : [],
    ),
    recordByline: `${card.space.name} · ${time(card.newest_at)}`,
    actions: [],
    target: {
      href: link(card.record),
      label: task ? "Open task" : "Open members",
    },
  } satisfies FeedRecord & { spaceId: string };
}

function groupDays<T extends FeedDay["cards"][number]>(
  cards: readonly Card[],
  timeZone: string,
  item: (card: Card) => T,
) {
  const date = new Intl.DateTimeFormat("en-US", {
    dateStyle: "long",
    timeZone,
  });
  const groups = new Map<string, T[]>();
  for (const card of cards) {
    const day = date.format(new Date(card.newest_at));
    const entry = item(card);
    const group = groups.get(day);
    if (group) group.push(entry);
    else groups.set(day, [entry]);
  }
  return [...groups].map(([day, cards]) => ({ day, cards }));
}

export function FeedClient({
  data,
  scope,
  navigation,
  spaces,
  space,
  spaceBanner,
  webBase,
  timeZone,
}: {
  data: FeedData;
  scope: FeedScope;
  navigation: RouteNavigation;
  spaces: readonly Space[];
  space?: Space;
  spaceBanner?: ReactNode;
  webBase: string;
  timeZone: string;
}) {
  const router = useRouter();
  const phone = usePhone();
  const current: Scope = { ...scope, activity: space ? "1" : undefined };
  const [query, change] = useAddressQuery(current, searchFor);
  const live = isReleased("live", navigation.released);
  const [shown, show] = useState<readonly Card[]>(data.items);
  const [moreCursor, setMore] = useState<string | null>();
  const more = moreCursor === undefined ? data.more : moreCursor;
  const [earlier, setEarlier] = useState<Page>();
  const [continuation, setContinuation] = useState<{
    mode: "earlier" | "more";
    kind: "loading" | "failed";
  }>();
  const [selectedId, select] = useState<string>();
  const [expanded, expand] = useState(false);
  const [states, setStates] = useState<ReadonlyMap<string, Set<string>>>(
    new Map(),
  );
  const [optimistic, setOptimistic] = useState<ReadonlySet<string>>(new Set());
  const [receipt, setReceipt] = useState<string>();
  const marks = useRef(new Set<string>());
  const pending = live
    ? data.items.filter(
        (card) =>
          !shown.some((old) => recordVersion(old) === recordVersion(card)),
      )
    : [];

  const reconcile = useEffectEvent((signal: AbortSignal) => {
    const ids = shown.filter((card) => card.asOf).map(({ id }) => id);
    if (!data.asOf || !ids.length) return;
    const batches = Array.from(
      { length: Math.ceil(ids.length / 100) },
      (_, index) =>
        readPage<CardState[]>(
          webBase,
          current,
          "card_states",
          {
            cards: ids.slice(index * 100, (index + 1) * 100).join(","),
          },
          signal,
        ),
    );
    void Promise.all(batches)
      .then((pages) => {
        if (signal.aborted) return;
        const next = new Map(ids.map((id) => [id, new Set<string>()]));
        for (const { id, unseen_changes } of pages.flat())
          next.set(id, new Set(unseen_changes));
        setStates(next);
      })
      .catch(() => undefined);
  });

  useEffect(() => {
    const request = new AbortController();
    reconcile(request.signal);
    return () => {
      request.abort();
    };
  }, [data]);

  function unseen(card: Card) {
    if (!card.asOf || optimistic.has(recordVersion(card))) return false;
    const changes = states.get(card.id);
    return !changes || changeIds(card).some((id) => changes.has(id));
  }

  async function mark(
    mark: SeenMark,
    cards: readonly Card[],
    spaceSlug?: string,
  ) {
    const versions = cards.map(recordVersion);
    setOptimistic((before) => new Set([...before, ...versions]));
    setReceipt(undefined);
    try {
      const response = await fetch(`${webBase}/web/seen-marks`, {
        method: "POST",
        headers: {
          "Content-Type": "application/json",
          "X-Lorebay-Request": "1",
        },
        body: JSON.stringify({
          namespace: scope.namespace,
          space: spaceSlug,
          mark,
        }),
        keepalive: true,
      });
      if (!response.ok) throw new Error("Seen mark failed");
      if (mark.kind === "all") setMore(undefined);
    } catch {
      setReceipt("Couldn’t mark changes seen. Try again.");
      setOptimistic(
        (before) =>
          new Set([...before].filter((version) => !versions.includes(version))),
      );
    } finally {
      router.refresh();
    }
  }

  function markCard(id: string) {
    const card = shown.find((entry) => entry.id === id);
    if (!card?.asOf || !unseen(card) || marks.current.has(recordVersion(card)))
      return;
    const matchesSelection = data.items.some(
      (entry) =>
        recordVersion(entry) === recordVersion(card) &&
        changeIds(entry).join(",") === changeIds(card).join(","),
    );
    const position = (matchesSelection ? data.asOf : undefined) ?? card.asOf;
    marks.current.add(recordVersion(card));
    void mark(
      { kind: "card", card: id, as_of: position, mutes: "apply" },
      [card],
      card.space.slug,
    ).finally(() => {
      marks.current.delete(recordVersion(card));
    });
  }

  async function load(mode: "earlier" | "more") {
    if (continuation?.kind === "loading") return;
    if (mode === "earlier" && !earlier && data.earlier?.items.length) {
      setEarlier(data.earlier);
      return;
    }
    let cursor = mode === "earlier" ? (earlier ?? data.earlier)?.cursor : more;
    if (!cursor) return;
    setContinuation({ mode, kind: "loading" });
    try {
      const displayed = new Set(shown.map(({ id }) => id));
      let page: Page;
      do {
        page = await readPage<Page>(
          webBase,
          current,
          mode === "more" && data.asOf ? "more" : "earlier",
          { cursor },
        );
        cursor = page.cursor;
      } while (cursor && page.items.every(({ id }) => displayed.has(id)));
      if (mode === "earlier")
        setEarlier({
          items: [...(earlier?.items ?? []), ...page.items],
          cursor: page.cursor,
        });
      else {
        show((cards) => mergeCards(cards, page.items));
        setMore(page.cursor);
      }
      setContinuation(undefined);
    } catch {
      setContinuation({ mode, kind: "failed" });
    }
  }

  function markAll(asOf: string) {
    if (marks.current.has("all")) return;
    marks.current.add("all");
    const { agent, person, kind, space } = scope;
    void mark(
      {
        kind: "all",
        as_of: asOf,
        mutes: "apply",
        filters: { agent, person, kind },
      },
      [...shown, ...pending],
      space,
    ).finally(() => {
      marks.current.delete("all");
    });
  }

  const nav = {
    ...navigation,
    onNavigate: (href: string) => {
      router.push(href);
    },
  };
  const item = (card: Card) =>
    project(card, unseen(card), webBase, nav, timeZone);
  const selected = [...shown, ...(earlier?.items ?? [])].find(
    ({ id }) => id === selectedId,
  );
  const filtered = Boolean(
    scope.agent || scope.person || scope.kind.length || (!space && scope.space),
  );
  const destination = basedRouteHref(
    webBase,
    space ? "tasks" : "namespace",
    space
      ? { namespace: scope.namespace, space: space.slug }
      : { namespace: scope.namespace },
  );
  const props = {
    navigation: nav,
    webBase,
    phone,
    state: "ready",
    backLabel: "Back to Spaces",
    spaceBanner,
    emptyAction: destination
      ? { label: space ? "Open Tasks" : "Browse spaces", href: destination }
      : undefined,
    filter: {
      fields: [
        ...(space
          ? []
          : [
              {
                id: "space",
                label: "Space",
                single: true,
                options: spaces.map(({ slug, name }) => ({
                  value: slug,
                  label: name,
                })),
              },
            ]),
        ...data.fields.filter(
          ({ id }) =>
            id === "kind" ||
            expanded ||
            phone ||
            Boolean(query[id as "person" | "agent"]),
        ),
      ],
      value: {
        space: !space && query.space ? [query.space] : [],
        agent: query.agent ? [query.agent] : [],
        person: query.person ? [query.person] : [],
        kind: query.kind,
      },
      onChange: (value) => {
        change({
          space: space?.slug ?? value.space?.[0],
          agent: value.agent?.[0],
          person: value.person?.[0],
          kind: [...(value.kind ?? [])].sort(),
        });
      },
      expanded,
      onMore: () => {
        expand(!expanded);
      },
    },
    days: groupDays(shown, timeZone, item),
    earlierDays: groupDays(
      (earlier?.items ?? []).filter(
        ({ id }) => !shown.some((card) => card.id === id),
      ),
      timeZone,
      item,
    ),
    selected: selected && item(selected),
    onSelect: (id) => {
      select(id);
      if (id) markCard(id);
    },
    onMarkCard: markCard,
    onMarkAll:
      data.asOf &&
      (shown.some(unseen) || pending.length || more || data.relatedIds.length)
        ? () => {
            if (data.asOf) markAll(data.asOf);
          }
        : undefined,
    pending:
      live && pending.length
        ? {
            label: `${pending.length.toString()} new · Show`,
            show: () => {
              const retained =
                space || !data.asOf
                  ? shown
                  : shown.filter(
                      (card) =>
                        !unseen(card) ||
                        data.items.some(({ id }) => id === card.id),
                    );
              show(mergeCards(pending, retained));
              setMore(undefined);
            },
          }
        : undefined,
    more: more
      ? {
          kind: continuation?.mode === "more" ? continuation.kind : "more",
          load: () => {
            void load("more");
          },
        }
      : undefined,
    earlier:
      data.earlier &&
      (earlier || data.earlier.items.length || data.earlier.cursor)
        ? earlier?.cursor === null
          ? { kind: "end" }
          : {
              kind:
                continuation?.mode === "earlier" ? continuation.kind : "more",
              load: () => {
                void load("earlier");
              },
            }
        : undefined,
    related: spaces
      .filter(({ id }) => data.relatedIds.includes(id))
      .flatMap(({ slug, name }) => {
        const href = basedRouteHref(webBase, "space_feed", {
          namespace: scope.namespace,
          space: slug,
        });
        return href ? [{ href, label: `${name} Activity` }] : [];
      }),
    listState:
      data.total === 0 && !shown.length
        ? filtered
          ? "no-match"
          : "empty"
        : data.asOf && !more
          ? "caught-up"
          : undefined,
    receipt,
  } satisfies FeedViewProps;

  return space ? (
    <ActivityView
      {...props}
      space={space.name}
      spaceId={space.id}
      spaceSlug={space.slug}
      namespace={scope.namespace}
    />
  ) : (
    <FeedView {...props} />
  );
}
