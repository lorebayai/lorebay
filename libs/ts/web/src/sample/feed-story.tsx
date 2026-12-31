import { sampleNavigation } from "./frame";
import { routePath } from "../routes";
import { withStoryPins } from "./story-pin-controls";
import { world } from "@lorebay/ui/story-data";
import { FeedArrivalContext } from "../views/catch-up/catch-up/feed/feed-arrivals";
import {
  FeedView,
  type FeedDay,
  type FeedItem,
  type FeedViewProps,
} from "../views/catch-up/catch-up/feed/feed-view";
import { ActivityView } from "../views/spaces/spaces/activity/activity-view";
import { FrameWebBase, spaceActivityAddress } from "../shell/app-frame";
import {
  intersectSampleRouteScope,
  sampleRouteAddress,
  SampleRouteScope,
} from "./sample-destination";
import { SampleAppFrame } from "./frame-search";
import { AgentFace } from "@lorebay/ui/at-work-now";
import type { DisplayFilterGroup } from "@lorebay/ui/display-menu";
import { StateChip, type StateChipTone } from "@lorebay/ui/state-chip";
import { LifeBuoy, MessagesSquare, Tag, Target } from "lucide-react";
import {
  createContext,
  useContext,
  useState,
  use,
  type ComponentProps,
} from "react";
import {
  currentSpaceFrame,
  mayReadSpace,
  SpaceStoryDestination,
  SpaceStoryLinks,
  useRoutedSpaceFrame,
  useSpaceStoryNavigation,
  useSpaceStoryReader,
  useSpaceStorySession,
} from "./space-story-route";
import { sharedFrame } from "./frame";
import { cappedFeedCards, fiftyUnseenCards } from "./feed-cap-data";
import { projectSpaceStream, streamRequestId } from "./space-stream";
import {
  addressState,
  cards,
  cardChanges,
  changesIn,
  hasUnseenChanges,
  kinds,
  sampleSpaceNotice,
  spaceStoryViewer,
  spaceActor,
  spacesAddress,
  streamSpaces,
  stressCards,
  type SpaceId,
  type StreamCard,
} from "./spaces-shared";

const lateTask = routePath("task", {
  namespace: world.org.slug,
  space: "crew",
  key: "T-18",
});
// A verdict given long after its delivery forms a card of its own.
const lateVerdictCards: readonly StreamCard[] = [
  {
    id: "late-verdict",
    space: "crew",
    title: "Write the launch FAQ",
    key: "T-18",
    href: lateTask,
    date: "Today",
    time: "12 min ago",
    author: "Priya Nair",
    person: true,
    changes: [
      {
        kind: "Results",
        author: "Priya Nair",
        person: true,
        text: "Accepted version 2",
        href: lateTask,
      },
    ],
    covers: [
      {
        id: "launch-faq",
        kind: "document",
        title: "Write the launch FAQ",
        version: 2,
        state: "Accepted",
      },
    ],
  },
];

type FilterSelections = {
  space?: string;
  person?: string;
  agent?: string;
  kind: string[];
};

const spaceIds: readonly SpaceId[] = ["crew", "ops", "research"];
const spaceIcons = { crew: Tag, research: MessagesSquare, ops: LifeBuoy };
const spaceTint = {
  crew: "tint-1",
  research: "tint-2",
  ops: "tint-3",
} as const;
const LinkedFeedCards = createContext<readonly StreamCard[] | undefined>(
  undefined,
);
const people = (card: StreamCard) => [
  { author: card.author, person: card.person },
  ...cardChanges(card),
];

function filterValue(card: StreamCard, field: string) {
  switch (field) {
    case "space":
      return [card.space];
    case "agent":
      return people(card)
        .filter((who) => !who.person)
        .map((who) => who.author);
    case "person":
      return people(card)
        .filter((who) => who.person)
        .map((who) => who.author);
    case "kind":
      return [
        ...(card.headline && card.key?.startsWith("G-")
          ? ["Goal updates"]
          : []),
        ...cardChanges(card).map(({ kind }) => kind),
        ...(card.covers?.length ? ["Results"] : []),
      ];
    default:
      return [];
  }
}

function matches(card: StreamCard, filters: FilterSelections) {
  if (filters.space && !filterValue(card, "space").includes(filters.space))
    return false;
  if (filters.person && !filterValue(card, "person").includes(filters.person))
    return false;
  if (filters.agent && !filterValue(card, "agent").includes(filters.agent))
    return false;
  if (
    filters.kind.length > 0 &&
    !filters.kind.some((value) => filterValue(card, "kind").includes(value))
  )
    return false;
  return true;
}

/** Stand-ins that show the feed with names in another script. */
export type FeedNames = { space: string; agent: string };
const Names = createContext<FeedNames | undefined>(undefined);

function keepUnits(text: string) {
  return text
    .replace(
      /\b(Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec) (?=\d)/gu,
      "$1\u00a0",
    )
    .replace(/(\d) (?=ms\b|min\b)/gu, "$1\u00a0");
}

const storyStateTones: Readonly<Record<string, StateChipTone>> = {
  "Off track": "off",
  Failed: "off",
  Declined: "off",
  Canceled: "off",
  Returned: "off",
  "At risk": "risk",
  "Waiting on you": "risk",
  Achieved: "on",
  Accepted: "on",
  Done: "on",
  Working: "info",
};

function driveCard(
  card: StreamCard,
  unseen: boolean,
  phone: boolean,
  scopedToSpace: boolean,
  names?: FeedNames,
): FeedItem {
  const spaceName =
    (card.space === "crew" && names?.space) || streamSpaces[card.space];
  const actor = spaceActor(card.author, card.person);
  const actorName =
    actor.kind === "agent"
      ? names && card.author === "Harbor"
        ? names.agent
        : actor.agent.name
      : actor.person.name;
  const firstChange = card.changes[0];
  const results = card.covers?.map((file) => ({
    id: file.id,
    title: file.title,
    state: file.state,
    href: card.href,
  }));
  const includeSpace = !scopedToSpace && spaceName !== card.title;
  const allDeliveriesByLead =
    Boolean(results && results.length > 0) &&
    card.changes.every((change) => change.author === card.author) &&
    firstChange?.kind === "Results" &&
    !card.headline;
  const summary =
    allDeliveriesByLead && results
      ? `${actorName} delivered ${String(results.length)} ${results.length === 1 ? "result" : "results"}${includeSpace ? `, ${spaceName}` : ""}`
      : firstChange
        ? `${firstChange.text.startsWith(actorName) ? "" : `${actorName}: `}${keepUnits(firstChange.text)}${includeSpace ? `, ${spaceName}` : ""}`
        : includeSpace
          ? spaceName
          : undefined;
  const failureSummary =
    card.status === "Failed" && firstChange
      ? keepUnits(firstChange.text)
      : undefined;
  const phoneSummary =
    results && results.length > 0
      ? `${String(results.length)} ${results.length === 1 ? "result" : "results"}`
      : (card.status ??
        `${String(card.changes.length)} ${card.changes.length === 1 ? "change" : "changes"}`);
  const hasRequest = Boolean(streamRequestId(card));
  const isGoal = Boolean(card.key?.startsWith("G-"));
  return {
    id: card.id,
    title: card.title,
    summary,
    phoneSummary,
    failureSummary,
    icon: isGoal ? Target : spaceIcons[card.space],
    tint: spaceTint[card.space],
    media:
      actor.kind === "agent" ? (
        <AgentFace
          agent={{
            name: actorName,
            harness: actor.agent.harness,
            tone: actor.agent.tone,
          }}
          size={phone ? "feed-phone" : "feed"}
        />
      ) : undefined,
    unseen,
    status: card.status ? (
      <StateChip tone={storyStateTones[card.status] ?? "neutral"}>
        {card.status}
      </StateChip>
    ) : undefined,
    results: results?.slice(0, 2),
    question: hasRequest
      ? {
          label: "Open request in Inbox",
          href: routePath("inbox", { namespace: world.org.slug }),
        }
      : undefined,
    targetHref: card.href,
  };
}

function FeedScenario({
  state = "default",
  phone = false,
  activity = false,
  addressedSpace,
}: {
  state?: string;
  phone?: boolean;
  activity?: boolean;
  addressedSpace?: string;
}) {
  const names = use(Names);
  const [filters, setFilters] = useState<FilterSelections>(
    (): FilterSelections => {
      if (state === "one-space") return { space: "crew", kind: [] };
      if (state === "filtered") return { kind: ["Results"], agent: "Harbor" };
      return { kind: [] };
    },
  );
  const [shortcuts, setShortcuts] = useState(true);
  const [recovered, setRecovered] = useState(false);
  const [sealed, setSealed] = useState(
    state === "caught-up" || state.startsWith("earlier"),
  );
  const [earlier, setEarlier] = useState(
    state === "earlier-end" ? Infinity : state.startsWith("earlier") ? 4 : 0,
  );
  const [limit, setLimit] = useState(activity ? 20 : 50);
  const [showNew, setShowNew] = useState(false);
  const [readArrivals, setReadArrivals] = useState<ReadonlySet<string>>(
    () => new Set(),
  );
  const linkSession = useSpaceStorySession([]);
  const routedFrame = useRoutedSpaceFrame();
  const webBase = useContext(FrameWebBase);
  const routeScope = intersectSampleRouteScope(
    useContext(SampleRouteScope),
    routedFrame,
  );
  const { seen, setSeen } = linkSession;
  const inheritedReader = useSpaceStoryReader();
  const profile = inheritedReader?.viewer ?? spaceStoryViewer(state);
  const [destination, setDestination] = useSpaceStoryNavigation();
  const scopeKey = activity
    ? ((addressedSpace ?? "crew") as SpaceId)
    : undefined;
  const scope = scopeKey && streamSpaces[scopeKey];
  const linkedCards = useContext(LinkedFeedCards);
  const capCards =
    state === "unseen-cap"
      ? cappedFeedCards
      : state === "fifty-unseen"
        ? fiftyUnseenCards
        : linkedCards;
  const source =
    state === "empty"
      ? []
      : state === "worst-case"
        ? stressCards
        : state === "late-verdict"
          ? lateVerdictCards
          : (capCards ?? cards);
  const actorId =
    inheritedReader?.access.id ??
    [...world.people].find((actor) => actor.name === profile.name)?.id ??
    "elena";
  const readableSpaces = spaceIds.filter(
    (id) =>
      (routedFrame?.spaces.some((entry) => entry.id === id) ?? true) &&
      mayReadSpace(linkSession, id, actorId),
  );
  const scoped = source.filter(
    (item) =>
      readableSpaces.includes(item.space) &&
      (!scopeKey || item.space === scopeKey),
  );
  const readable = scoped.map((card) =>
    projectSpaceStream(card, linkSession, profile.name),
  );
  const filtered = readable.filter((item) => matches(item, filters));
  const pending =
    state === "new-while-reading"
      ? filtered.filter((item) => item.pending)
      : [];
  const active = showNew
    ? [...pending, ...filtered.filter((item) => !item.pending)]
    : filtered.filter((item) => !item.pending);
  const isUnseen = (item: StreamCard) => hasUnseenChanges(item, seen);
  const unseen = sealed ? [] : active.filter(isUnseen);
  const inCurrent = (item: StreamCard) =>
    !sealed && (isUnseen(item) || readArrivals.has(item.id));
  const reading = active.filter(inCurrent);
  const older = active.filter((item) => !inCurrent(item));
  const more = reading.slice(limit);
  const current = reading.slice(0, limit);

  function updateFilters(next: FilterSelections) {
    setFilters(next);
    setSealed(false);
    setEarlier(0);
  }

  function markSeen(ids: readonly string[]) {
    setSeen((previous) => [...new Set([...previous, ...ids])]);
  }

  function markArrivalsRead(ids: readonly string[]) {
    const read = pending.filter(({ id }) => ids.includes(id));
    setReadArrivals(
      (previous) => new Set([...previous, ...read.map(({ id }) => id)]),
    );
    markSeen(read.flatMap(changesIn));
  }

  function markCard(id: string) {
    const card = readable.find((item) => item.id === id);
    if (!card) return;
    setReadArrivals((previous) => new Set([...previous, id]));
    markSeen(changesIn(card));
  }

  function grouped(
    items: readonly StreamCard[],
    showUnseen: boolean,
  ): FeedDay[] {
    return [...new Set(items.map(({ date }) => date))].map((date) => ({
      day: date,
      cards: items
        .filter((item) => item.date === date)
        .map((item) =>
          driveCard(item, showUnseen && isUnseen(item), phone, activity, names),
        ),
    }));
  }

  const optionsFor = (field: "person" | "agent") =>
    [...new Set(readable.flatMap((card) => filterValue(card, field)))].map(
      (value) => ({
        id: value,
        label: value,
        count: readable.filter((record) =>
          filterValue(record, field).includes(value),
        ).length,
      }),
    );

  const displayFilters: DisplayFilterGroup[] = [
    ...(scope
      ? []
      : [
          {
            id: "space",
            label: "Space",
            options: readableSpaces.map((id) => ({
              id,
              label: streamSpaces[id],
              count: readable.filter((record) => record.space === id).length,
            })),
            value: filters.space ?? "__all__",
            onChange: (next: string) => {
              updateFilters({
                ...filters,
                space: next === "__all__" ? undefined : next,
              });
            },
          },
        ]),
    {
      id: "person",
      label: "Person",
      options: optionsFor("person"),
      value: filters.person ?? "__all__",
      onChange: (next: string) => {
        updateFilters({
          ...filters,
          person: next === "__all__" ? undefined : next,
        });
      },
    },
    {
      id: "agent",
      label: "Agent",
      options: optionsFor("agent"),
      value: filters.agent ?? "__all__",
      onChange: (next: string) => {
        updateFilters({
          ...filters,
          agent: next === "__all__" ? undefined : next,
        });
      },
    },
    {
      id: "kind",
      label: "Kind",
      multiple: true,
      options: kinds.map((value) => ({
        id: value,
        label: value,
        count: readable.filter((record) =>
          filterValue(record, "kind").includes(value),
        ).length,
      })),
      values: filters.kind,
      onValuesChange: (values: string[]) => {
        updateFilters({ ...filters, kind: values });
      },
    },
  ];

  const isFiltered = Boolean(
    filters.space || filters.person || filters.agent || filters.kind.length,
  );
  const viewState = addressState(state);
  const view: FeedViewProps = {
    navigation: sampleNavigation(
      { ...sharedFrame, ...routedFrame, ...routeScope },
      (href) => {
        const target = sampleRouteAddress(webBase, href, routeScope);
        if (target) setDestination(target.href);
      },
    ),
    phone,
    state: viewState,
    scope,
    backLabel: "Back to Feed",
    onBack: () => {
      setDestination(activity ? spacesAddress : routePath("feed"));
    },
    notice: sampleSpaceNotice(state, {
      retry: () => {
        setRecovered(true);
      },
      recovered,
    }),
    display: {
      filters: displayFilters,
      changed: isFiltered,
      onReset: () => {
        updateFilters({ kind: [] });
      },
    },
    days: grouped(current, true),
    earlierDays: grouped(older.slice(0, earlier), false),
    onOpenCard: (id) => {
      markCard(id);
    },
    onMarkCard: markCard,
    emptyAction: {
      label: activity ? "Open Tasks" : "Browse spaces",
      onClick: () => {
        setDestination(
          activity
            ? routePath("tasks", {
                namespace: "rowanfield",
                space: scopeKey ?? "crew",
              })
            : spacesAddress,
        );
      },
    },
    onMarkAll: unseen.length
      ? () => {
          markSeen(active.flatMap(changesIn));
        }
      : undefined,
    pending:
      !showNew && pending.length
        ? {
            label: `${String(pending.length)} new · Show`,
            show: () => {
              setShowNew(true);
            },
          }
        : undefined,
    earlier:
      older.length > earlier
        ? {
            kind:
              state === "earlier-loading"
                ? "loading"
                : state === "earlier-failed" && earlier === 4
                  ? "failed"
                  : "more",
            load: () => {
              setEarlier(earlier + 4);
            },
          }
        : earlier > 0
          ? { kind: "end" }
          : undefined,
    more:
      activity && more.length
        ? {
            kind: "more",
            load: () => {
              setLimit(limit + 20);
            },
          }
        : undefined,
    related:
      !activity && more.length
        ? [...new Set(more.map((item) => item.space))].map((id) => ({
            href: spaceActivityAddress(
              routePath("space", { namespace: "rowanfield", space: id }),
            ),
            label: `${streamSpaces[id]} Activity`,
          }))
        : undefined,
    listState:
      state === "empty"
        ? "empty"
        : active.length === 0
          ? "no-match"
          : !activity || !more.length
            ? "caught-up"
            : undefined,
  };
  const available = viewState === "ready" || viewState === "loading";
  if (destination)
    return (
      <LinkedFeedCards.Provider value={capCards}>
        <SpaceStoryDestination
          readerState={state}
          session={linkSession}
          href={destination}
          phone={phone}
          onBack={() => {
            setDestination(undefined);
          }}
          navigate={setDestination}
          readOnly={state.startsWith("read-only")}
        />
      </LinkedFeedCards.Provider>
    );
  return (
    <SpaceStoryLinks navigate={setDestination}>
      <SampleAppFrame
        origin={{ session: linkSession, phone }}
        {...sharedFrame}
        {...currentSpaceFrame(
          linkSession,
          sharedFrame,
          undefined,
          profile.name,
        )}
        {...routedFrame}
        viewer={profile}
        area={activity ? "spaces" : "feed"}
        spaceId={
          activity ? (available ? scopeKey : undefined) : routedFrame?.spaceId
        }
        section={
          activity ? (available ? "feed" : undefined) : routedFrame?.section
        }
        spacePageLayout={activity && available}
        hideDesktopHeader={!activity && available}
        breadcrumb={
          activity && available
            ? {
                ancestors: [
                  {
                    label: scope ?? streamSpaces.crew,
                    href: routePath("space", {
                      namespace: "rowanfield",
                      space: scopeKey ?? "crew",
                    }),
                  },
                ],
                current: "Feed",
              }
            : undefined
        }
        singleKeyShortcuts={shortcuts}
        onSingleKeyShortcutsChange={setShortcuts}
        onNavigate={setDestination}
        onSignOut={() => {
          setDestination(routePath("sign_in"));
        }}
      >
        <FeedArrivalContext
          value={
            state === "new-while-reading"
              ? {
                  pendingIds: new Set(pending.map(({ id }) => id)),
                  onRead: markArrivalsRead,
                }
              : null
          }
        >
          {activity ? (
            <ActivityView
              {...view}
              space={scope ?? streamSpaces.crew}
              namespace="rowanfield"
              spaceId={scopeKey ?? "crew"}
              spaceSlug={scopeKey ?? "crew"}
              days={view.days.map((day) => ({
                ...day,
                cards: day.cards.map((card) => ({
                  ...card,
                  spaceId: scopeKey ?? "crew",
                })),
              }))}
              earlierDays={view.earlierDays.map((day) => ({
                ...day,
                cards: day.cards.map((card) => ({
                  ...card,
                  spaceId: scopeKey ?? "crew",
                })),
              }))}
            />
          ) : (
            <FeedView {...view} />
          )}
        </FeedArrivalContext>
      </SampleAppFrame>
    </SpaceStoryLinks>
  );
}

const PinnedFeed = withStoryPins(FeedScenario);

export function FeedStory({
  names,
  ...props
}: ComponentProps<typeof PinnedFeed> & { names?: FeedNames }) {
  return (
    <Names value={names}>
      <PinnedFeed {...props} />
    </Names>
  );
}
