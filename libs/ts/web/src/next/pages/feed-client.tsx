"use client";

import { agentName, feedAgentName } from "../../agent-name";
import { useLocale, useTranslations } from "#translator";
import { formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import { AgentFace } from "@lorebay/ui/at-work-now";
import type { DisplayFilterGroup } from "@lorebay/ui/display-menu";
import { personLabel } from "@lorebay/ui/person-label";
import { useSidePanelPhone } from "@lorebay/ui/side-panel";
import { StateChip, type StateChipTone } from "@lorebay/ui/state-chip";
import { Layers, ListTodo, Target } from "lucide-react";
import {
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { feedSentenceNamesActor, type FeedCard } from "../../api/catch-up";
import { isReleased } from "../../capabilities";
import {
  allowedRouteHref,
  basedRouteHref,
  type RouteNavigation,
} from "../../shell/route-navigation";
import { useAppNavigate, useAppRefresh } from "../../shell/navigation";
import {
  FeedView,
  type FeedDay,
  type FeedItem,
  type FeedViewProps,
} from "../../views/catch-up/catch-up/feed/feed-view";
import { ActivityView } from "../../views/spaces/spaces/activity/activity-view";
import type { ActorSource, FeedData, FeedPage, FeedScope } from "./feed-data";
import { useWebSettings } from "../../shell/web-settings";
import { feedUnseenLimit } from "../../web-settings";
import { readCardStates, useFeedMarks } from "./feed-reading";
import { useAddressQuery } from "./use-address-query";
import { usePhone } from "./use-phone";

type Space = { id: string; slug: string; name: string; archived: boolean };
type Scope = FeedScope & { activity?: "1" };
type Row = { card: FeedCard; asOf?: string; markId?: string; unseen: boolean };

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

function changes(card: FeedCard) {
  return card.lines.flatMap((line) => line.changes);
}

function version({ card, markId }: Pick<Row, "card" | "markId">) {
  return [markId ?? card.id, ...changes(card).sort()].join(",");
}

function markFor(row: Row, asOf: string) {
  return {
    space: row.card.space.id,
    mark: {
      kind: "card" as const,
      card: row.markId ?? row.card.id,
      as_of: asOf,
      mutes: "apply" as const,
    },
  };
}

function order(a: FeedCard, b: FeedCard) {
  return (
    (a.newest_at < b.newest_at ? 1 : a.newest_at > b.newest_at ? -1 : 0) ||
    (a.id < b.id ? 1 : a.id > b.id ? -1 : 0)
  );
}

function rows(page: FeedPage): Row[] {
  return page.items.map((card) => ({
    card,
    asOf: page.asOf,
    unseen: Boolean(page.asOf),
  }));
}

// News on a card that isn't drawn waits behind Show, markable when all of it shows.
function arrived(card: FeedCard, markId?: string, asOf?: string): Row {
  return { card, unseen: true, asOf: markId ? asOf : undefined, markId };
}

function combine(primary: Row[], retained: Row[]) {
  const ids = new Set<string>();
  const owned = new Set<string>();
  return [...primary, ...retained]
    .filter(({ card }) => {
      const keys = changes(card);
      if (ids.has(card.id) || keys.some((id) => owned.has(id))) return false;
      ids.add(card.id);
      for (const id of keys) owned.add(id);
      return true;
    })
    .sort((a, b) => order(a.card, b.card));
}

function leaves(line: FeedCard["lines"][number]): FeedCard["lines"] {
  return line.folded.length ? line.folded.flatMap(leaves) : [line];
}

function covered(previous: FeedCard, current: FeedCard) {
  const ids = new Set(changes(previous));
  const lines = current.lines.flatMap((line) =>
    line.changes.every((id) => ids.has(id))
      ? [line]
      : leaves(line).filter((leaf) => leaf.changes.every((id) => ids.has(id))),
  );
  return {
    ...current,
    newest_at: previous.newest_at,
    lines,
    count: lines.flatMap((line) => line.changes).length,
  };
}

type Stream = {
  source: FeedData;
  shown: Row[];
  staged: Row[];
  head?: FeedCard;
  bulk?: string;
  nextBulk?: string;
  recoverBulk?: boolean;
  access: Map<string, boolean>;
  cursor: string | null;
  relatedIds: string[];
  pages: number;
  earlier?: FeedPage;
  // Earlier card ids whose state read failed, for Try again.
  missing: string[];
  awaitingBulkRead?: boolean;
};

function stream(data: FeedData, access: Map<string, boolean>): Stream {
  const shown = rows(data);
  const asOf =
    data.items.every(({ space }) => access.has(space.id)) &&
    data.relatedIds.every((id) => access.has(id))
      ? data.asOf
      : undefined;
  return {
    source: data,
    shown,
    staged: [],
    head: data.items[0],
    bulk: asOf,
    nextBulk: asOf,
    access,
    cursor: data.cursor,
    relatedIds: data.relatedIds,
    pages: 0,
    missing: [],
  };
}

function pageSearch(
  scope: Scope,
  mode: string,
  params: Record<string, string>,
) {
  const search = searchFor(scope);
  if (scope.space) search.set("space", scope.space);
  if (scope.activity) search.set("activity", scope.activity);
  search.set("mode", mode);
  for (const [key, value] of Object.entries(params)) search.set(key, value);
  return search.toString();
}

async function readPage<T>(
  base: string,
  scope: Scope,
  mode: string,
  params: Record<string, string>,
  signal: AbortSignal,
): Promise<T> {
  const response = await fetch(
    `${base}/web/feed?${pageSearch(scope, mode, params)}`,
    {
      signal,
    },
  );
  if (!response.ok) throw new Error("Feed read failed");
  return (await response.json()) as T;
}

// The card states route takes at most 100 ids.
const CARD_BATCH = 100;

function cardStateQueries(scope: Scope, ids: Iterable<string>, seen: boolean) {
  const cards = [...new Set(ids)];
  const batches = [];
  for (let index = 0; index < cards.length; index += CARD_BATCH) {
    batches.push(
      pageSearch(scope, "card_states", {
        cards: cards.slice(index, index + CARD_BATCH).join(","),
        ...(seen ? { seen: "1" } : {}),
      }),
    );
  }
  return batches;
}

/** The ids, unique and in query order, whose batch had no answer. */
function unanswered(ids: readonly string[], answers: readonly unknown[]) {
  return ids.filter((_, index) => !answers[Math.floor(index / CARD_BATCH)]);
}

function actorOptions(
  t: Translate,
  compare: (a: string, b: string) => number,
  source: ActorSource,
  kind: "person" | "agent",
  reader?: string,
  spaceId?: string,
  keep?: string,
) {
  // The second part tells apart people, or agents, who share a name.
  const found = new Map<string, { name: string; detail?: string }>();
  for (const group of source) {
    const add = (id: string, name: string, detail?: string) => {
      if (spaceId && group.spaceId !== spaceId && id !== keep) return;
      found.set(id, { name, detail: detail ?? found.get(id)?.detail });
    };
    for (const actor of group.actors) {
      if (actor.kind === kind)
        add(
          actor.id,
          kind === "agent"
            ? agentName(
                t,
                actor.name,
                actor.sponsor && {
                  id: actor.sponsor.id,
                  name: actor.sponsor.name,
                },
                reader,
              )
            : actor.name,
          kind === "person" ? actor.username : undefined,
        );
      if (kind === "person" && actor.sponsor)
        add(actor.sponsor.id, actor.sponsor.name);
    }
  }
  const names = [...found.values()].map(({ name }) => name);
  return [...found]
    .map(([value, { name, detail }]) => ({
      value,
      label:
        detail && names.indexOf(name) !== names.lastIndexOf(name)
          ? t("web.catchUp.feed.actorLabel", {
              name: `\u2068${name}\u2069`,
              detail: `\u2068${detail}\u2069`,
            })
          : name,
    }))
    .sort((a, b) => compare(a.label, b.label));
}

const feedKindKeys = {
  goal_updates: "web.catchUp.feed.kindGoalUpdates",
  results: "web.catchUp.feed.kindResults",
  answers: "web.catchUp.feed.kindAnswers",
  knowledge: "web.catchUp.feed.kindKnowledge",
  people_and_live_views: "web.catchUp.feed.kindPeopleAndLiveViews",
} as const;

const feedStateKeys = {
  canceled: "web.catchUp.feed.stateCanceled",
  done: "web.catchUp.feed.stateDone",
  failed: "web.catchUp.feed.stateFailed",
  planned: "web.catchUp.feed.statePlanned",
  waiting: "web.catchUp.feed.stateWaiting",
  working: "web.catchUp.feed.stateWorking",
  achieved: "web.catchUp.feed.stateAchieved",
  active: "web.catchUp.feed.stateActive",
  declined: "web.catchUp.feed.stateDeclined",
  dropped: "web.catchUp.feed.stateDropped",
  proposed: "web.catchUp.feed.stateProposed",
  changes_requested: "web.catchUp.feed.stateReturned",
} as const;

type CardRecord = FeedCard["lines"][number]["records"][number];

const actorTones = ["tint-1", "tint-2", "tint-3"] as const;

function actorTone(id: string): (typeof actorTones)[number] {
  let hash = 0;
  for (let index = 0; index < id.length; index++) {
    hash = (hash * 31 + id.charCodeAt(index)) >>> 0;
  }
  return actorTones[hash % actorTones.length] ?? "tint-1";
}

function requestInboxLabel(
  t: Translate,
  request: NonNullable<FeedCard["lines"][number]["request"]>,
) {
  switch (request.kind) {
    case "question":
      return request.blocking
        ? t("web.catchUp.feed.openQuestionInboxBlocking")
        : t("web.catchUp.feed.openQuestionInbox");
    case "approval":
      return request.blocking
        ? t("web.catchUp.feed.openApprovalInboxBlocking")
        : t("web.catchUp.feed.openApprovalInbox");
    case "proposal":
    case "result":
      return request.blocking
        ? t("web.catchUp.feed.openReviewInboxBlocking")
        : t("web.catchUp.feed.openReviewInbox");
    case "goal_proposal":
    case "achievement":
      return request.blocking
        ? t("web.catchUp.feed.openGoalDecisionInboxBlocking")
        : t("web.catchUp.feed.openGoalDecisionInbox");
    default:
      return request.blocking
        ? t("web.catchUp.feed.openRequestInboxBlocking")
        : t("web.catchUp.feed.openRequestInbox");
  }
}

function actorLabelText(
  t: Translate,
  line: FeedCard["lines"][number],
  reader?: string,
) {
  const actor = line.actor;
  if (!actor) return undefined;
  if (actor.kind === "agent") {
    return feedAgentName(t, line.kind, actor.name, actor.sponsor, reader);
  }
  return personLabel(t, actor);
}

const feedStateTones: Readonly<Record<string, StateChipTone>> = {
  failed: "off",
  declined: "off",
  canceled: "off",
  dropped: "off",
  changes_requested: "off",
  waiting: "risk",
  done: "on",
  achieved: "on",
  working: "info",
  active: "info",
  planned: "neutral",
  proposed: "neutral",
};

function project(
  t: Translate,
  card: FeedCard,
  unseen: boolean,
  base: string,
  navigation: RouteNavigation,
  phone: boolean,
  scopedToSpace: boolean,
  reader?: string,
) {
  const scope = {
    namespace: navigation.namespace ?? "",
    space: card.space.slug,
  };
  function link(
    record: {
      kind: string;
      short_link: string | null;
      key: string | null;
      path?: string | null;
    },
    history = false,
  ) {
    if (["space", "person", "agent"].includes(record.kind)) {
      const members = basedRouteHref(base, "space_members", scope);
      return allowedRouteHref(base, navigation, members, "space_members");
    }
    // Open the direct page route when its route key is present, skipping the short-link redirect.
    const paged =
      (record.kind === "request" && record.key) ||
      (record.kind === "task" && record.key) ||
      (record.kind === "goal" && record.key) ||
      (record.kind === "knowledge" && record.path);
    const short = allowedRouteHref(
      base,
      navigation,
      paged ? undefined : (record.short_link ?? undefined),
    );
    if (short) return short;
    const keyed = { ...scope, key: record.key ?? "" };
    const href =
      record.kind === "task" && record.key
        ? basedRouteHref(base, "task", keyed)
        : record.kind === "goal" && record.key
          ? basedRouteHref(base, "goal", keyed)
          : record.kind === "request" && record.key
            ? basedRouteHref(base, "request", keyed)
            : record.kind === "knowledge" && record.path
              ? basedRouteHref(base, "knowledge", {
                  ...scope,
                  path: history ? `${record.path}/history` : record.path,
                })
              : undefined;
    return allowedRouteHref(base, navigation, href);
  }

  const task = card.record.kind === "task";
  const goal = card.record.kind === "goal";
  const flatLines = card.lines.flatMap(leaves);

  type Newest = { record: CardRecord; at: string };
  const deliveries = new Map<string, Newest & { title: string }>();
  const reviews = new Map<string, Newest & { state: string }>();
  function keepNewest<T extends Newest>(found: Map<string, T>, next: T) {
    const held = found.get(next.record.id);
    const newer = held
      ? (next.record.version ?? 0) - (held.record.version ?? 0) ||
        Date.parse(next.at) - Date.parse(held.at)
      : 1;
    if (newer > 0) found.set(next.record.id, next);
  }
  for (const { counts, records, at, result } of flatLines) {
    const record = records[0];
    if (!record || !result || result.removed) continue;
    if (counts.result_delivered) {
      const own = card.record.kind === "task" && card.record.id === record.id;
      const title =
        result.headline ??
        (own ? card.record.title : (record.key ?? card.record.title));
      keepNewest(deliveries, { record, at, title });
    }
    const review = counts.verdict_accepted
      ? { state: t("web.catchUp.feed.verdictAccepted") }
      : counts.verdict_declined
        ? { state: t("web.catchUp.feed.verdictDeclined") }
        : counts.task_returned
          ? { state: t("web.catchUp.feed.verdictReturned") }
          : undefined;
    if (review && record.version)
      keepNewest(reviews, { record, at, ...review });
  }
  const results = [
    ...new Set([...deliveries.keys(), ...reviews.keys()]),
  ].flatMap((id) => {
    const delivery = deliveries.get(id);
    const review = reviews.get(id);
    const reviewed = review?.record.version ?? 0;
    const delivered = delivery?.record.version ?? 0;
    if (review?.record.key && (!delivery || reviewed > delivered)) {
      const own = card.record.kind === "task" && card.record.id === id;
      const heading = own ? card.record.title : review.record.key;
      return [
        {
          id: review.record.id,
          title: heading,
          state: review.state,
          href: link(review.record),
        },
      ];
    }
    const current = reviewed === delivered ? review : undefined;
    return delivery?.title
      ? [
          {
            id: delivery.record.id,
            title: delivery.title,
            state: current?.state,
            href: link(delivery.record),
          },
        ]
      : [];
  });

  // For space-anchored cards with a single non-space record (such as Knowledge changes),
  // open that entry directly instead of always falling back to Members.
  let targetHref = link(card.record);
  if (card.record.kind === "space") {
    const lineHrefs = new Set(
      flatLines.flatMap((line) => {
        const history = Boolean(line.counts.knowledge_removed);
        const entry =
          line.counts.knowledge_approved &&
          line.records.find(
            (record) => record.kind === "knowledge" && record.path,
          );
        const resolved = (entry ? [entry] : line.records)
          .filter(
            (record) => !["space", "person", "agent"].includes(record.kind),
          )
          .map((record) => link(record, history))
          .find(Boolean);
        return resolved ? [resolved] : [];
      }),
    );
    if (lineHrefs.size === 1) {
      targetHref = [...lineHrefs][0];
    }
  }

  const state = card.record.review ?? card.record.state;
  const stateWord = state
    ? Object.hasOwn(feedStateKeys, state)
      ? t(feedStateKeys[state as keyof typeof feedStateKeys])
      : state
    : undefined;

  const primaryLine = flatLines[0] ?? card.lines[0];
  const primaryActor = primaryLine?.actor ?? undefined;
  const actorText = primaryLine
    ? actorLabelText(t, primaryLine, reader)
    : undefined;
  const includeSpace = !scopedToSpace && card.space.name !== card.record.title;
  const deliveryLines = flatLines.filter(
    (line) => line.counts.result_delivered,
  );
  const allDeliveriesByPrimary =
    Boolean(primaryLine?.counts.result_delivered) &&
    Boolean(primaryActor?.id) &&
    deliveryLines.length > 0 &&
    deliveryLines.every((line) => line.actor?.id === primaryActor?.id);
  let summary: string | undefined;
  if (allDeliveriesByPrimary && deliveries.size > 0 && actorText) {
    summary = includeSpace
      ? t("web.catchUp.feed.deliveredResultsInSpace", {
          actor: `\u2068${actorText}\u2069`,
          count: deliveries.size,
          space: `\u2068${card.space.name}\u2069`,
        })
      : t("web.catchUp.feed.deliveredResults", {
          actor: `\u2068${actorText}\u2069`,
          count: deliveries.size,
        });
  } else if (primaryLine) {
    const text = primaryLine.text;
    const named =
      feedSentenceNamesActor(primaryLine) ||
      Boolean(actorText && text.startsWith(actorText));
    if (actorText && !named) {
      summary = includeSpace
        ? t("web.catchUp.feed.summaryWithActorAndSpace", {
            actor: `\u2068${actorText}\u2069`,
            text: `\u2068${text}\u2069`,
            space: `\u2068${card.space.name}\u2069`,
          })
        : t("web.catchUp.feed.summaryWithActor", {
            actor: `\u2068${actorText}\u2069`,
            text: `\u2068${text}\u2069`,
          });
    } else {
      summary = includeSpace
        ? t("web.catchUp.feed.summaryWithSpace", {
            text: `\u2068${text}\u2069`,
            space: `\u2068${card.space.name}\u2069`,
          })
        : text;
    }
  }

  const failureLine =
    card.record.state === "failed"
      ? (flatLines.find(
          (line) => line.counts.task_failed || line.kind === "task_failed",
        ) ?? primaryLine)
      : undefined;
  const failureSummary = failureLine?.text;

  const phoneSummary =
    results.length > 0
      ? t("web.catchUp.feed.resultCount", { count: results.length })
      : (stateWord ?? t("web.catchUp.feed.changeCount", { count: card.count }));

  const requestLine = flatLines.find((line) => line.request);
  const inboxHref = requestLine?.request
    ? allowedRouteHref(
        base,
        navigation,
        basedRouteHref(base, "inbox", { namespace: scope.namespace }),
        "inbox",
      )
    : undefined;

  return {
    id: card.id,
    readingVersion: changes(card).join(","),
    spaceId: card.space.id,
    title: card.record.title,
    summary,
    phoneSummary,
    failureSummary,
    icon: task ? ListTodo : goal ? Target : Layers,
    media:
      primaryActor?.kind === "agent" ? (
        <AgentFace
          agent={{
            name: primaryActor.name,
            harness: primaryActor.vendor?.name,
            tone: actorTone(primaryActor.id),
          }}
          size={phone ? "feed-phone" : "feed"}
        />
      ) : undefined,
    unseen,
    status: stateWord ? (
      <StateChip
        tone={state ? (feedStateTones[state] ?? "neutral") : "neutral"}
      >
        {stateWord}
      </StateChip>
    ) : undefined,
    results: results.length > 0 ? results.slice(0, 2) : undefined,
    question:
      requestLine?.request && inboxHref
        ? {
            label: requestInboxLabel(t, requestLine.request),
            href: inboxHref,
          }
        : undefined,
    targetHref,
  } satisfies FeedItem & { spaceId: string };
}

function groupDays<T extends FeedDay["cards"][number]>(
  locale: string,
  cards: readonly FeedCard[],
  timeZone: string,
  item: (card: FeedCard) => T,
) {
  const fmt = formats(locale, timeZone);
  const groups = new Map<string, T[]>();
  for (const card of cards) {
    const day = fmt.dateTime(card.newest_at, { dateStyle: "long" });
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
  viewerId,
  reader,
}: {
  data: FeedData;
  scope: FeedScope;
  navigation: RouteNavigation;
  spaces: readonly Space[];
  space?: Space;
  spaceBanner?: ReactNode;
  webBase: string;
  timeZone: string;
  viewerId: string;
  reader?: string;
}) {
  const t = useTranslations();
  const locale = useLocale();
  const maxUnseen = feedUnseenLimit(useWebSettings().lists.largeRows);
  const compare = formats(locale).compare;
  const navigate = useAppNavigate();
  const refresh = useAppRefresh();
  const narrow = usePhone();
  const panelPhone = useSidePanelPhone();
  const phone = narrow || panelPhone;
  const current: Scope = { ...scope, activity: space ? "1" : undefined };
  const [query, change] = useAddressQuery(current, searchFor);
  const applied = searchFor(query).toString() === searchFor(current).toString();
  const live = isReleased("live", navigation.released);
  const access = new Map(
    (space ? [space] : spaces)
      .filter(({ id }) => !data.spaceId || id === data.spaceId)
      .map(({ id, archived }) => [id, archived]),
  );
  const [view, draw] = useState(() => stream(data, access));
  const [continuation, setContinuation] = useState<{
    mode: "earlier" | "more";
    kind: "loading" | "failed";
  }>();
  const [optimistic, setOptimistic] = useState(new Set<string>());
  const acknowledged = useRef(new Set<string>());
  const [receipt, setReceipt] = useState<"markSeenFailed">();
  const [refreshFailed, setRefreshFailed] = useState(false);
  const [actors, setActors] = useState<{
    key: string;
    data: FeedData;
    found: ActorSource;
  }>();
  // Counts each time a filter opens.
  const [opened, setOpened] = useState(0);
  // Restarts reconcile when Show changes view mid-refresh, since an active run cannot see it.
  const [restarts, restart] = useState(0);
  const loadRequest = useRef<AbortController>(undefined);
  const refreshRequest = useRef<AbortController>(undefined);
  const loadVersion = useRef(0);
  const latestData = useRef(data);
  useLayoutEffect(() => {
    latestData.current = data;
  }, [data]);
  const allowed = (card: FeedCard) => access.has(card.space.id);
  const retained = view.shown.filter(({ card }) => allowed(card));
  const shown = view.awaitingBulkRead ? [] : retained;
  const history = (view.earlier?.items ?? []).filter(allowed);
  const pending = view.staged.filter(({ card }) => allowed(card));
  const historyBase = view.awaitingBulkRead
    ? undefined
    : (view.earlier ?? data.earlier);
  const marks = useFeedMarks(
    webBase,
    navigation.namespaceId ?? scope.namespace,
    viewerId,
    Boolean(data.asOf),
    () => {
      refresh();
    },
  );

  const readable = new Set((space ? [space] : spaces).map(({ id }) => id));
  const readableKey = [...readable].sort().join(",");

  const readActors = useEffectEvent((signal: AbortSignal) => {
    if (!(opened || query.agent || query.person)) return;
    if (actors?.key === readableKey && actors.data === data) return;
    readPage<{ actors: ActorSource }>(
      webBase,
      {
        namespace: navigation.namespaceId ?? scope.namespace,
        space: space?.id,
        activity: current.activity,
        kind: [],
      },
      "actors",
      {},
      signal,
    ).then(
      (answer) => {
        setActors({ key: readableKey, data, found: answer.actors });
      },
      () => {
        // The loaded rows' actors stay; opening the filter again reads again.
      },
    );
  });

  // Not on `data`: a refresh alone must not read the lists again.
  useEffect(() => {
    const controller = new AbortController();
    readActors(controller.signal);
    return () => {
      controller.abort();
    };
  }, [opened, readableKey, query.agent, query.person]);

  function openFilter(open: boolean) {
    if (open) setOpened((times) => times + 1);
  }

  function cancelLoad() {
    loadRequest.current?.abort();
    loadRequest.current = undefined;
    setContinuation(undefined);
  }

  function canMark(row: Row, asOf: string) {
    return marks.current?.canMark(markFor(row, asOf)) ?? true;
  }

  const reconcile = useEffectEvent(async ({ signal }: AbortController) => {
    if (view.source === data) return;
    const startLoadVersion = loadVersion.current;
    const settled = [...acknowledged.current];
    const previous = new Map(retained.map((row) => [row.card.id, row]));
    const held = new Map(pending.map((row) => [row.card.id, row]));
    const at = stream(data, access);
    let fresh = at.shown;
    let moreFailed = false;
    try {
      for (let index = 0; index < view.pages && at.cursor; index++) {
        const page: FeedPage = await readPage(
          webBase,
          current,
          data.asOf ? "more" : "earlier",
          { cursor: at.cursor },
          signal,
        );
        fresh = combine(rows(page), fresh);
        at.cursor = page.cursor;
        at.pages++;
      }
    } catch {
      moreFailed = true;
    }
    const requested = new Set([
      ...previous.keys(),
      ...held.keys(),
      ...history.map(({ id }) => id),
      ...view.missing,
    ]);
    const results = await readCardStates(
      webBase,
      cardStateQueries(current, requested, Boolean(data.asOf)),
      signal,
    );

    const latest = new Map(fresh.map((row) => [row.card.id, row]));
    // An updated card pushed past the pages read has no position to mark it with.
    const wanted = new Set(
      (data.asOf && !moreFailed ? results : [])
        .flatMap((batch) => batch?.items ?? [])
        .flatMap(({ card, hasUnseen }) => {
          const ids = [card.id, ...(card.requested_ids ?? [])];
          const old = ids
            .flatMap((id) => [previous.get(id), held.get(id)])
            .filter((row) => row !== undefined);
          const updated =
            allowed(card) &&
            hasUnseen &&
            !ids.some((id) => latest.has(id)) &&
            old.length > 0 &&
            old.every(
              (row) => version({ card: row.card }) !== version({ card }),
            );
          return updated ? [card.id] : [];
        }),
    );
    try {
      for (let cursor = at.cursor; wanted.size && cursor;) {
        const page: FeedPage = await readPage(
          webBase,
          current,
          "more",
          { cursor },
          signal,
        );
        for (const row of rows(page))
          if (wanted.delete(row.card.id)) latest.set(row.card.id, row);
        cursor = page.cursor;
      }
    } catch {
      moreFailed = true;
    }
    if (signal.aborted) return;
    if (loadVersion.current !== startLoadVersion) {
      restart((n) => n + 1);
      return;
    }
    const ready: Row[] = [];
    const earlier: FeedCard[] = [];
    const staged: Row[] = [];
    const resolved = new Map<string, string>();
    const withheld: Row[] = [];
    let stalePosition = fresh.some(({ card }) => !allowed(card));

    function place(row: Row, old?: Row, unseen: string[] = []) {
      if (view.awaitingBulkRead && !row.unseen) return;
      const { card } = row;
      const updated =
        old && changes(card).some((id) => !changes(old.card).includes(id));
      const sealed = row.asOf || !data.asOf;
      const bulkReading = optimistic.has("all") || view.awaitingBulkRead;
      const arrival =
        (live || bulkReading) &&
        (old
          ? updated
          : bulkReading ||
            held.has(card.id) ||
            !view.head ||
            order(card, view.head) < 0);
      if ((row.unseen || !data.asOf) && (arrival || !sealed)) {
        if (sealed) staged.push(row);
        else withheld.push(row);
        if (old && !view.awaitingBulkRead) {
          const retained = covered(old.card, card);
          if (
            retained.lines.length &&
            changes(retained).length === changes(old.card).length
          )
            ready.push({
              card: retained,
              asOf: old.asOf && canMark(old, old.asOf) ? old.asOf : undefined,
              markId: old.markId ?? old.card.id,
              unseen: changes(retained).some((id) => unseen.includes(id)),
            });
        }
      } else {
        ready.push(row);
      }
    }

    for (const { card, unseen, hasUnseen, markId, asOf } of results.flatMap(
      (batch) =>
        batch?.items.map((item) => ({ ...item, asOf: batch.asOf })) ?? [],
    )) {
      if (!allowed(card)) continue;
      const aliases = card.requested_ids ?? [card.id];
      const old =
        previous.get(card.id) ??
        aliases.map((id) => previous.get(id)).find(Boolean);
      const page = latest.get(card.id);
      if (page) latest.delete(card.id);
      for (const id of aliases) {
        resolved.set(id, card.id);
        if (id !== card.id && latest.delete(id)) stalePosition = true;
      }
      const row = { card, unseen: hasUnseen };
      const heldRow = held.get(card.id);
      const position = [page, old, heldRow].find(
        (candidate) =>
          candidate?.asOf &&
          version({ card: candidate.card }) === version(row) &&
          canMark(candidate, candidate.asOf),
      );
      if (page && version(page) !== version(row)) stalePosition = true;
      const needsPosition = [old, heldRow].some(
        (candidate) =>
          candidate?.unseen &&
          (!candidate.asOf || !canMark(candidate, candidate.asOf)),
      );
      if (old || page || heldRow) {
        const fresh = needsPosition && markId && asOf;
        if (
          needsPosition &&
          !position &&
          !fresh &&
          old &&
          version({ card: old.card }) === version(row)
        )
          ready.push(row);
        else
          place(
            {
              ...row,
              asOf: position?.asOf ?? (fresh || undefined),
              markId: position?.markId ?? (fresh ? markId : undefined),
            },
            old,
            unseen,
          );
      } else if (row.unseen) staged.push(arrived(card, markId, asOf));
      else if (view.earlier) earlier.push(card);
    }
    const unread = new Set(unanswered([...requested], results));
    for (const id of requested) {
      if (!unread.has(id) && latest.delete(id)) stalePosition = true;
    }
    for (const row of latest.values()) {
      const old = previous.get(row.card.id);
      if (allowed(row.card))
        place(row, old, old?.unseen ? changes(old.card) : []);
    }
    // A refused batch says nothing about its rows, so they stay as drawn.
    for (const id of unread) {
      if (!resolved.has(id)) resolved.set(id, id);
      if (latest.has(id) || view.awaitingBulkRead) continue;
      const kept = previous.get(id);
      const waiting = held.get(id);
      if (kept) ready.push(kept);
      if (waiting) staged.push(waiting);
    }

    const failed = moreFailed || results.some((batch) => !batch);
    const lostAccess =
      [...view.access].some(([id, archived]) => access.get(id) !== archived) ||
      shown.some(({ card }) => !resolved.has(card.id));
    const recoverBulk = Boolean(
      data.asOf && (view.recoverBulk || lostAccess || stalePosition),
    );
    const nextBulk =
      stalePosition || withheld.length || failed ? undefined : at.bulk;
    const nextShown = combine(ready, []);
    const historyIds = new Set([
      ...history.map(({ id }) => id),
      ...view.missing,
    ]);
    const missing = [...unread].filter((id) => historyIds.has(id));
    const nextEarlier = view.earlier && {
      ...view.earlier,
      items: combine(rows({ items: earlier, cursor: null }), []).map(
        ({ card }) => card,
      ),
    };
    draw({
      ...at,
      shown: nextShown,
      staged: combine(staged, []),
      head: view.head ?? (staged.length ? undefined : at.head),
      bulk: recoverBulk
        ? undefined
        : staged.length || withheld.length
          ? view.bulk
          : nextBulk,
      nextBulk,
      recoverBulk,
      relatedIds: (staged.length
        ? [...new Set([...view.relatedIds, ...at.relatedIds])]
        : at.relatedIds
      ).filter((id) => access.has(id)),
      earlier: nextEarlier,
      missing: nextEarlier ? missing : [],
    });
    for (const key of settled) acknowledged.current.delete(key);
    if (settled.length)
      setOptimistic(
        (before) =>
          new Set([...before].filter((key) => !settled.includes(key))),
      );
    setRefreshFailed(
      failed || Boolean(stalePosition && data.asOf && !nextBulk),
    );
  });

  useEffect(() => {
    const controller = new AbortController();
    refreshRequest.current = controller;
    queueMicrotask(() => {
      if (!controller.signal.aborted) void reconcile(controller);
    });
    return () => {
      controller.abort();
    };
  }, [data, restarts]);

  useLayoutEffect(
    () => () => {
      refreshRequest.current?.abort();
    },
    [data],
  );

  useEffect(
    () => () => {
      loadRequest.current?.abort();
      loadRequest.current = undefined;
      setContinuation(undefined);
    },
    [],
  );

  function settle(key: string, ok: boolean) {
    if (ok) acknowledged.current.add(key);
    else {
      setReceipt("markSeenFailed");
      setOptimistic(
        (before) => new Set([...before].filter((id) => id !== key)),
      );
    }
    refresh();
  }

  function unseen(row: Row) {
    return (
      row.unseen && !optimistic.has("all") && !optimistic.has(version(row))
    );
  }

  function markCard(id: string) {
    const row = shown.find(({ card }) => card.id === id);
    if (!applied || !row?.asOf || !unseen(row)) return;
    const key = version(row);
    const sender = marks.current;
    const input = markFor(row, row.asOf);
    if (!sender?.canMark(input)) return;
    const write = sender.enqueue(key, input);
    setOptimistic((before) => new Set([...before, key]));
    setReceipt(undefined);
    void write.then((result) => {
      if (marks.current === sender) settle(key, result === true);
    });
  }

  async function markAll() {
    const position = view.bulk;
    const sender = marks.current;
    if (
      !sender ||
      !position ||
      !applied ||
      view.awaitingBulkRead ||
      optimistic.has("all")
    )
      return;
    cancelLoad();
    setOptimistic((before) => new Set([...before, "all"]));
    setReceipt(undefined);
    const candidates = shown.flatMap((row) =>
      row.unseen && row.asOf && row.asOf !== position
        ? [
            {
              key: version(row),
              input: markFor(row, row.asOf),
              ids: changes(row.card),
              card: row.card.id,
            },
          ]
        : [],
    );
    const { agent, person, kind } = scope;
    const result = await sender.enqueue(
      "all",
      {
        space: space?.id ?? data.spaceId,
        mark: {
          kind: "all",
          as_of: position,
          mutes: "apply",
          filters: { agent, person, kind },
        },
      },
      candidates.length
        ? {
            queries: cardStateQueries(
              {
                ...current,
                namespace: navigation.namespaceId ?? current.namespace,
                space: space?.id ?? data.spaceId,
              },
              candidates.map(({ card }) => card),
              true,
            ),
            candidates,
          }
        : undefined,
    );
    if (marks.current !== sender) return;
    const ok = result === true;
    refreshRequest.current?.abort();
    cancelLoad();
    draw((before) =>
      ok
        ? {
            ...before,
            cursor: null,
            relatedIds: [],
            pages: 0,
            earlier: undefined,
            missing: [],
            bulk: undefined,
            awaitingBulkRead: true,
          }
        : {
            ...before,
            bulk: undefined,
            nextBulk: undefined,
            recoverBulk: true,
          },
    );
    settle("all", ok);
  }

  function continuationKind(mode: "earlier" | "more") {
    if (view.awaitingBulkRead || !applied || optimistic.has("all"))
      return "loading";
    return continuation?.mode === mode ? continuation.kind : "more";
  }

  async function load(mode: "earlier" | "more") {
    if (
      loadRequest.current ||
      view.awaitingBulkRead ||
      !applied ||
      optimistic.has("all")
    )
      return;
    const controller = new AbortController();
    const startData = view.source;
    loadRequest.current = controller;
    setContinuation({ mode, kind: "loading" });
    const earlier = mode === "earlier";
    const displayed = new Map(
      [...shown, ...pending].map((row) => [row.card.id, row]),
    );
    const displayedChanges = new Set(
      [...displayed.values()].flatMap(({ card }) => changes(card)),
    );
    const offScreen = (card: FeedCard) =>
      allowed(card) &&
      !displayed.has(card.id) &&
      !changes(card).some((id) => displayedChanges.has(id));
    const newCard = (card: FeedCard) => {
      if (!allowed(card)) return false;
      if (earlier)
        return offScreen(card) && !history.some(({ id }) => id === card.id);
      const old = displayed.get(card.id);
      return (
        !old || !old.asOf || version({ card: old.card }) !== version({ card })
      );
    };
    async function historyItems(ids: string[]) {
      const batches = await readCardStates(
        webBase,
        cardStateQueries(current, ids, true),
        controller.signal,
      );
      // A card read again may have merged into one already in Earlier.
      const found = batches.flatMap((batch) =>
        (batch?.items ?? []).flatMap((item) =>
          offScreen(item.card) ? [{ ...item, asOf: batch?.asOf }] : [],
        ),
      );
      return {
        items: found.flatMap(({ card, hasUnseen }) =>
          hasUnseen ? [] : [card],
        ),
        staged: found.flatMap(({ card, hasUnseen, markId, asOf }) =>
          hasUnseen ? [arrived(card, markId, asOf)] : [],
        ),
        missing: unanswered(ids, batches),
      };
    }

    let cursor = earlier ? historyBase?.cursor : view.cursor;
    try {
      if (earlier && view.missing.length) {
        const { items, staged, missing } = await historyItems(view.missing);
        if (controller.signal.aborted) return;
        const stale = latestData.current !== startData;
        loadVersion.current += 1;
        draw((before) => ({
          ...before,
          ...(stale ? { source: startData } : {}),
          missing,
          staged: combine(staged, before.staged),
          earlier: before.earlier && {
            ...before.earlier,
            items: combine(
              rows({ items, cursor: null }),
              rows(before.earlier),
            ).map(({ card }) => card),
          },
        }));
        setContinuation(undefined);
        if (stale) restart((n) => n + 1);
        return;
      }
      const first =
        earlier && !view.earlier
          ? await historyItems((historyBase?.items ?? []).map(({ id }) => id))
          : undefined;
      if (first?.missing.length) throw new Error("Feed read failed");
      let page: FeedPage = {
        items: first?.items ?? [],
        cursor: cursor ?? null,
      };
      while (!page.items.length && cursor) {
        const found: FeedPage = await readPage(
          webBase,
          current,
          !earlier && data.asOf ? "more" : "earlier",
          { cursor, ...(earlier ? { seen: "1" } : {}) },
          controller.signal,
        );
        cursor = found.cursor;
        page = {
          ...found,
          items: found.items.filter(newCard),
        };
      }
      if (controller.signal.aborted) return;
      const stale = latestData.current !== startData;
      loadVersion.current += 1;
      draw((before) =>
        earlier
          ? {
              ...before,
              ...(stale ? { source: startData } : {}),
              staged: combine(first?.staged ?? [], before.staged),
              earlier: {
                ...page,
                items: combine(
                  rows(page),
                  rows({ items: before.earlier?.items ?? [], cursor: null }),
                ).map(({ card }) => card),
              },
            }
          : stale
            ? {
                ...before,
                source: startData,
                cursor:
                  before.source === startData ? page.cursor : before.cursor,
                pages: page.items.length ? before.pages + 1 : before.pages,
              }
            : {
                ...before,
                shown: combine(rows(page), before.shown),
                cursor: page.cursor,
                pages: before.pages + 1,
              },
      );
      setContinuation(undefined);
      if (stale) restart((n) => n + 1);
      else if (!earlier && data.asOf && !view.nextBulk && page.items.length)
        refresh();
    } catch {
      if (!controller.signal.aborted) setContinuation({ mode, kind: "failed" });
    } finally {
      if (loadRequest.current === controller) loadRequest.current = undefined;
    }
  }

  const nav = {
    ...navigation,
    spaces: space
      ? navigation.spaces
      : spaces.map(({ id, slug, name }) => ({
          id,
          slug,
          name,
          href:
            basedRouteHref(webBase, "space", {
              namespace: scope.namespace,
              space: slug,
            }) ?? "",
        })),
    onNavigate: navigate,
  };
  const unread = new Set(shown.filter(unseen).map(({ card }) => card.id));
  const item = (card: FeedCard) =>
    project(
      t,
      card,
      unread.has(card.id),
      webBase,
      nav,
      phone,
      Boolean(space),
      reader,
    );
  const filtered = Boolean(
    scope.agent || scope.person || scope.kind.length || (!space && scope.space),
  );
  const address = { namespace: scope.namespace, space: space?.slug ?? "" };
  const paths = space
    ? ([
        ["tasks", t("web.catchUp.feed.openTasks")],
        ["space_members", t("web.catchUp.feed.openMembers")],
      ] as const)
    : ([["namespace", t("web.catchUp.feed.browseSpaces")]] as const);
  const emptyAction = [
    ...paths,
    ["home", t("web.catchUp.feed.openHome")],
    ["inbox", t("web.catchUp.feed.openInbox")],
  ] as const;
  const action = emptyAction.flatMap(([route, label]) => {
    const href = allowedRouteHref(
      webBase,
      nav,
      basedRouteHref(webBase, route, address),
      route,
    );
    return href ? [{ label, href }] : [];
  })[0] ?? {
    label: t("web.catchUp.feed.reloadFeed"),
    onClick: () => {
      refresh();
    },
  };

  const rowActors = [...shown.map(({ card }) => card), ...history].map(
    ({ space, lines }) => ({
      spaceId: space.id,
      actors: lines
        .flatMap(leaves)
        .flatMap(({ actor }) => (actor ? [actor] : [])),
    }),
  );
  // A later name wins, so the refreshed Feed's own come last.
  const allActors: ActorSource = [
    ...rowActors,
    ...(actors?.found ?? []).filter(({ spaceId }) => readable.has(spaceId)),
    ...data.actorSource,
  ];
  const spaceId = (slug?: string) =>
    slug ? (space?.id ?? spaces.find((s) => s.slug === slug)?.id) : undefined;
  const kindChoices = data.kinds.map(({ value }) => ({
    id: value,
    label: t(feedKindKeys[value]),
  }));
  const personOptions = actorOptions(
    t,
    compare,
    allActors,
    "person",
    reader,
    spaceId(query.space),
    query.person,
  ).map(({ value, label }) => ({ id: value, label }));
  const agentOptions = actorOptions(
    t,
    compare,
    allActors,
    "agent",
    reader,
    spaceId(query.space),
    query.agent,
  ).map(({ value, label }) => ({ id: value, label }));
  const displayFilters: DisplayFilterGroup[] = [
    ...(space
      ? []
      : [
          {
            id: "space",
            label: t("web.catchUp.feed.filterSpace"),
            options: spaces.map(({ slug, name }) => ({
              id: slug,
              label: name,
            })),
            value: query.space ?? "__all__",
            onChange: (next: string) => {
              const nextSpace = next === "__all__" ? undefined : next;
              const keepAgent =
                nextSpace === query.space ||
                actorOptions(
                  t,
                  compare,
                  allActors,
                  "agent",
                  reader,
                  spaceId(nextSpace),
                ).some((option) => option.value === query.agent);
              change({
                space: nextSpace,
                agent: keepAgent ? query.agent : undefined,
              });
            },
          },
        ]),
    {
      id: "person",
      label: t("web.catchUp.feed.filterPerson"),
      options: personOptions,
      value: query.person ?? "__all__",
      onChange: (next: string) => {
        change({ person: next === "__all__" ? undefined : next });
      },
    },
    {
      id: "agent",
      label: t("web.catchUp.feed.filterAgent"),
      options: agentOptions,
      value: query.agent ?? "__all__",
      onChange: (next: string) => {
        change({ agent: next === "__all__" ? undefined : next });
      },
    },
    {
      id: "kind",
      label: t("web.catchUp.feed.filterKind"),
      multiple: true,
      options: kindChoices,
      values: query.kind,
      onValuesChange: (values: string[]) => {
        change({ kind: [...values].sort() });
      },
    },
  ];

  const props = {
    navigation: nav,
    webBase,
    phone,
    state: "ready",
    backLabel: t("web.catchUp.feed.backToSpaces"),
    spaceBanner,
    emptyAction: action,
    display: {
      filters: displayFilters,
      changed: filtered,
      onReset: () => {
        change({
          space: space?.slug,
          agent: undefined,
          person: undefined,
          kind: [],
        });
      },
      onOpenChange: openFilter,
    },
    days: groupDays(
      locale,
      shown.map(({ card }) => card),
      timeZone,
      item,
    ),
    earlierDays: groupDays(
      locale,
      history.filter(({ id }) => !shown.some(({ card }) => card.id === id)),
      timeZone,
      item,
    ),
    onOpenCard: (id) => {
      if (!applied) return;
      markCard(id);
    },
    onMarkCard: applied ? markCard : undefined,
    onMarkAll:
      view.bulk &&
      (shown.some((row) => row.unseen) || view.cursor || view.relatedIds.length)
        ? () => {
            void markAll();
          }
        : undefined,
    markAllDisabled:
      !applied || Boolean(view.awaitingBulkRead) || optimistic.has("all"),
    pending:
      pending.length ||
      (view.recoverBulk && view.nextBulk && shown.some(unseen))
        ? {
            label: pending.length
              ? t("web.catchUp.feed.showNew", { count: pending.length })
              : t("web.catchUp.feed.show"),
            recovery: Boolean(view.recoverBulk),
            disabled:
              !applied ||
              Boolean(view.awaitingBulkRead) ||
              optimistic.has("all"),
            show: () => {
              if (!applied || view.awaitingBulkRead || optimistic.has("all"))
                return;
              cancelLoad();
              let unseenCount = 0;
              const next = combine(pending, shown).filter(
                (row) => space || !row.unseen || ++unseenCount <= maxUnseen,
              );
              const refreshing = view.source !== data;
              draw({
                ...view,
                shown: next,
                staged: [],
                head: next[0]?.card,
                bulk: view.nextBulk,
                recoverBulk: false,
                relatedIds: view.source.relatedIds.filter((id) =>
                  access.has(id),
                ),
              });
              if (refreshing) {
                refreshRequest.current?.abort();
                restart((n) => n + 1);
              } else if (data.asOf && !view.nextBulk) {
                refresh();
              }
            },
          }
        : undefined,
    more: view.cursor
      ? {
          kind: continuationKind("more"),
          load: () => {
            void load("more");
          },
        }
      : undefined,
    earlier:
      historyBase &&
      (view.earlier ||
        historyBase.cursor ||
        historyBase.items.some(
          ({ id }) =>
            ![...shown, ...pending].some(({ card }) => card.id === id),
        ))
        ? view.earlier?.cursor === null && !view.missing.length
          ? { kind: "end" }
          : {
              // A failed batch outranks the end of Earlier: its cards are still to read.
              kind:
                view.missing.length && continuationKind("earlier") !== "loading"
                  ? "failed"
                  : continuationKind("earlier"),
              load: () => {
                void load("earlier");
              },
            }
        : undefined,
    overflow: view.relatedIds.length > 0,
    related: spaces
      .filter(({ id }) => view.relatedIds.includes(id))
      .flatMap(({ slug, name }) => {
        const href = basedRouteHref(webBase, "space_feed", {
          namespace: scope.namespace,
          space: slug,
        });
        return href
          ? [
              {
                href,
                label: t("web.catchUp.feed.spaceActivity", {
                  name: `\u2068${name}\u2069`,
                }),
              },
            ]
          : [];
      }),
    listState:
      data.total === 0 && !shown.length && !pending.length
        ? filtered
          ? "no-match"
          : "empty"
        : data.asOf && !view.cursor
          ? "caught-up"
          : undefined,
    receipt: receipt && t("web.catchUp.feed.markSeenFailed"),
    retryRefresh: refreshFailed
      ? () => {
          refresh();
        }
      : undefined,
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
