import { sampleNavigation } from "./frame";
import { routePath } from "../routes";
import { withStoryPins } from "./story-pin-controls";
import { world } from "@lorebay/ui/story-data";
import { FeedArrivalContext } from "../views/catch-up/catch-up/feed/feed-arrivals";
import {
  FeedView,
  type FeedDay,
  type FeedItem,
  type FeedRecord,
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
import { AgentMark } from "@lorebay/ui/agent-mark";
import { Avatar, AvatarFallback } from "@lorebay/ui/avatar";
import { CheckPipsTrack, type CheckPipState } from "@lorebay/ui/check-pips";
import { FileShelf } from "@lorebay/ui/file-shelf";
import type { FeedCardChange } from "@lorebay/ui/feed-card";
import type { FilterField, FilterSelections } from "@lorebay/ui/filter-bar";
import { Link } from "@lorebay/ui/link";
import { Dot, type Tone } from "@lorebay/ui/space-list";
import { Tile } from "@lorebay/ui/tile";
import { LifeBuoy, MessagesSquare, Newspaper, Tag } from "lucide-react";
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
  spaceRequestAuthority,
  heldSpaceRequest,
  savedSpaceRequest,
  writeSpaceAnswer,
  SpaceStoryDestination,
  SpaceStoryLinks,
  useRoutedSpaceFrame,
  useSpaceStoryNavigation,
  useSpaceStoryReader,
  useSpaceStorySession,
} from "./space-story-route";
import { sharedFrame } from "./frame";
import { cappedFeedCards, fiftyUnseenCards } from "./feed-cap-data";
import { requests } from "./inbox";
import { files as libraryFiles, resultThumbnail } from "./space-files-data";
import { projectSpaceStream, streamRequestId } from "./space-stream";
import {
  addressState,
  cards,
  cardChanges,
  changeId,
  changesIn,
  hasUnseenChanges,
  foldedCounts,
  kinds,
  sampleSpaceNotice,
  spaceStoryViewer,
  spaceActor,
  spacesAddress,
  streamSpaces,
  stressCards,
  visibleCard,
  type Change,
  type SpaceId,
  type StreamCard,
} from "./spaces-shared";
import css from "../views/spaces/spaces/space-content.module.css";
import { LtrValue, DotValues } from "@lorebay/ui/ltr-value";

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
const fields = ["space", "goal", "agent", "kind", "people"] as const;
type Field = (typeof fields)[number];
const labels: Record<Field, string> = {
  space: "Space",
  goal: "Goal",
  agent: "Agent",
  kind: "Kind",
  people: "People",
};
const spaceIds: readonly SpaceId[] = ["crew", "ops", "research"];
const spaceIcons = { crew: Tag, research: MessagesSquare, ops: LifeBuoy };
const spaceTint = {
  crew: "tint-1",
  research: "tint-2",
  ops: "tint-3",
} as const;
const statusTone: Readonly<Record<string, Tone>> = {
  "Off track": "attention",
  "At risk": "attention",
  Achieved: "good",
  Accepted: "good",
  "Waiting on you": "attention",
  Returned: "attention",
};
const LinkedFeedCards = createContext<readonly StreamCard[] | undefined>(
  undefined,
);
const people = (card: StreamCard) => [
  { author: card.author, person: card.person },
  ...cardChanges(card),
];
const checked = (checks: readonly string[]) =>
  checks.filter((value) => value === "passed").length;

function filterValue(card: StreamCard, field: string) {
  switch (field) {
    case "space":
      return [card.space];
    case "goal":
      return card.key?.startsWith("G-") ? [card.title] : [];
    case "agent":
      return people(card)
        .filter((who) => !who.person)
        .map((who) => who.author);
    case "people":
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
  return Object.entries(filters).every(
    ([field, values]) =>
      !values.length ||
      values.some((value) => filterValue(card, field).includes(value)),
  );
}

function fieldOptions(
  scoped: readonly StreamCard[],
  field: Field,
): FilterField {
  const values =
    field === "kind"
      ? kinds
      : [...new Set(scoped.flatMap((card) => filterValue(card, field)))];
  return {
    id: field,
    label: labels[field],
    options: values.map((value) => ({
      value,
      label: field === "space" ? streamSpaces[value as SpaceId] : value,
      count: scoped.filter((record) =>
        filterValue(record, field).includes(value),
      ).length,
    })),
  };
}

/** Stand-ins that show the feed with names in another script. */
export type FeedNames = { space: string; agent: string };
const Names = createContext<FeedNames | undefined>(undefined);

function Actor({ name, person }: { name: string; person?: boolean }) {
  const actor = spaceActor(name, person);
  const names = use(Names);
  if (actor.kind === "agent")
    return (
      <AgentMark
        {...actor.agent}
        {...(names && name === "Harbor" && { name: names.agent })}
        variant="plain"
        nested
      />
    );
  return (
    <span className={css.actor}>
      <Avatar size="sm" aria-hidden="true">
        <AvatarFallback>{actor.person.initial}</AvatarFallback>
      </Avatar>
      {actor.person.name}
    </span>
  );
}

function keepUnits(text: string) {
  return text
    .replace(
      /\b(Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec) (?=\d)/gu,
      "$1\u00a0",
    )
    .replace(/(\d) (?=ms\b|min\b)/gu, "$1\u00a0");
}

function driveCard(
  card: StreamCard,
  unseen: boolean,
  knowTarget: (card: StreamCard, href: string) => void,
  openDecision = false,
  phone = false,
  names?: FeedNames,
): FeedItem {
  function changePresentation(change: Change): FeedCardChange {
    const href = change.href;
    return {
      id: changeId(card, change),
      byline: <Actor name={change.author} person={change.person} />,
      sentence: (
        <>
          {href ? (
            <Link
              variant="inline"
              href={href}
              onClick={() => {
                knowTarget(card, href);
              }}
            >
              <bdi>{keepUnits(change.text)}</bdi>
            </Link>
          ) : (
            <bdi>{keepUnits(change.text)}</bdi>
          )}
          {change.quote && <q dir="auto">{keepUnits(change.quote)}</q>}
        </>
      ),
      figure: change.status ? (
        <Dot tone={statusTone[change.status]} word={change.status} />
      ) : undefined,
    };
  }
  const reading = card.reading?.changes[0];
  const folding = card.folded?.changes[0];
  return {
    id: card.id,
    title: card.title,
    space: (card.space === "crew" && names?.space) || streamSpaces[card.space],
    time: keepUnits(card.time),
    icon: spaceIcons[card.space],
    tint: spaceTint[card.space],
    unseen,
    quote: card.headline,
    byline: (
      <span className={css.actor}>
        <Actor name={card.author} person={card.person} />
        {card.claimedHealth && <span>{card.claimedHealth}</span>}
      </span>
    ),
    status: card.status && (
      <span className={css.actor}>
        <Dot tone={statusTone[card.status]} word={card.status} />
        {card.reason && keepUnits(card.reason)}
      </span>
    ),
    checks: card.checks && (
      <span className={css.actor}>
        <CheckPipsTrack
          variant="pips"
          name="Checks"
          items={card.checks.map((state, index) => ({
            key: String(index + 1),
            label: `Check ${String(index + 1)}`,
            state: (state === "claimed"
              ? "says"
              : state === "pending"
                ? "unchecked"
                : state) as CheckPipState,
          }))}
        />
        <LtrValue>
          {checked(card.checks)} of {card.checks.length}
          {!phone && " checked"}
        </LtrValue>
      </span>
    ),
    changes: card.changes
      .filter((item) => !openDecision || item.status !== "Waiting on you")
      .map(changePresentation),
    results: !!card.covers?.length && (
      <FileShelf
        title={card.covers[0]?.state ? "Result" : `Results from ${card.title}`}
        variant="attachments"
        items={card.covers.map((file) => {
          const record = libraryFiles.find(({ id }) => id === file.id);
          return {
            id: file.id,
            title: file.title,
            preview: file.preview ?? resultThumbnail(file),
            note: file.detail,
            state: file.state,
            stateTone:
              file.state === "Accepted"
                ? "accepted"
                : file.state === "Returned"
                  ? "returned"
                  : undefined,
            href: record
              ? routePath("file", {
                  namespace: world.org.slug,
                  space: card.space,
                  path: `${record.task}/${record.filename}`,
                }) +
                "?v=" +
                String(file.version)
              : card.href,
          };
        })}
      />
    ),
    folds: [
      ...(folding && card.folded
        ? [
            {
              id: "changes",
              label: (
                <>
                  <Actor name={folding.author} person={folding.person} />
                  <bdi>
                    {foldedCounts(card.folded.changes)
                      .map(({ count, label }) => `${String(count)} ${label}`)
                      .join(", ")}
                  </bdi>
                </>
              ),
              changes: card.folded.changes.map(changePresentation),
            },
          ]
        : []),
      ...(reading && card.reading
        ? [
            {
              id: "reading",
              label: (
                <>
                  <bdi>
                    {card.reading.label} · {card.reading.changes.length}{" "}
                    readings · Latest
                  </bdi>{" "}
                  <Actor name={reading.author} person={reading.person} />{" "}
                  <bdi>{keepUnits(reading.text)}</bdi>
                </>
              ),
              changes: card.reading.changes.map(changePresentation),
            },
          ]
        : []),
    ],
  };
}

function FeedScenario({
  state = "default",
  phone = false,

  activity = false,
  addressedSpace,
  addressedRecord,
}: {
  state?: string;
  phone?: boolean;

  activity?: boolean;
  addressedSpace?: string;
  addressedRecord?: string;
}) {
  const names = use(Names);
  const [selectedRecord, setSelectedRecord] = useState(addressedRecord);
  const [expanded, setExpanded] = useState(false);
  const [filters, setFilters] = useState<FilterSelections>(
    (): FilterSelections => {
      if (state === "one-space") return { space: ["crew"] };
      if (state === "filtered") return { kind: ["Results"], agent: ["Harbor"] };
      return {};
    },
  );
  const [shortcuts, setShortcuts] = useState(true);
  const [recovered, setRecovered] = useState(false);
  const [mutesOpen, setMutesOpen] = useState(state === "muted");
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
  const [feedback, setFeedback] = useState<string>();
  const linkSession = useSpaceStorySession(state === "muted" ? ["Harbor"] : []);
  const routedFrame = useRoutedSpaceFrame();
  const webBase = useContext(FrameWebBase);
  const routeScope = intersectSampleRouteScope(
    useContext(SampleRouteScope),
    routedFrame,
  );
  const { mute, setMute, seen, setSeen } = linkSession;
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
  const projected = scoped.map((card) =>
    projectSpaceStream(card, linkSession, profile.name),
  );
  const readable = projected.flatMap((item) => {
    const next = visibleCard(item, mute);
    return next ? [next] : [];
  });
  const selectedKey =
    selectedRecord ?? (state === "record" ? cards[0]?.id : undefined);
  const addressed = projected.find(({ id }) => id === selectedKey);
  const selected = addressed && visibleCard(addressed, mute);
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

  function clearSelect(id?: string) {
    setSelectedRecord(id ?? "");
  }

  function filter(nextFilters: FilterSelections) {
    setFilters(nextFilters);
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

  function markTarget(card: StreamCard, href: string) {
    const ids = cardChanges(card)
      .filter(
        (item) => item.href === href || (!item.href && href === card.href),
      )
      .map((item) => changeId(card, item));
    if (href === card.href && card.headline) ids.push(`${card.id}:headline`);
    markSeen(ids);
  }

  function showRecord(id?: string) {
    const card = projected.find((item) => item.id === id);
    if (card) markTarget(card, card.href);
    clearSelect(id);
  }

  function markCard(id: string) {
    const card = readable.find((item) => item.id === id);
    if (!card) return;
    setReadArrivals((previous) => new Set([...previous, id]));
    markSeen(changesIn(card));
  }

  function muteRecord(key: string) {
    if (!selected || mute.includes(key)) return;
    if (mute.length >= 100) {
      setFeedback(
        "You can mute up to 100 agents and goals in Rowanfield. Unmute one to mute another.",
      );
      return;
    }
    const next = [...mute, key];
    if (!visibleCard(selected, next)) clearSelect();
    setMute(next);
    setFeedback(undefined);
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
          driveCard(
            item,
            showUnseen && isUnseen(item),
            markTarget,
            false,
            phone,
            names,
          ),
        ),
    }));
  }

  const viewState = selectedKey && !selected ? "unknown" : addressState(state);
  const request = requests.find(
    ({ id }) => selected && id === streamRequestId(selected),
  );
  const authority =
    request &&
    spaceRequestAuthority(linkSession, request, state, inheritedReader);
  const own = authority?.own;
  const held =
    request &&
    authority &&
    heldSpaceRequest(linkSession, request, authority.access);
  const canDecide =
    authority?.canAct &&
    !state.startsWith("read-only") &&
    (state !== "offline" || recovered) &&
    (inheritedReader?.writable ?? true);
  const goalKey = selected?.key?.startsWith("G-") ? selected.key : undefined;
  const record: FeedRecord | undefined = selected && {
    ...driveCard(selected, false, markTarget, !!request, phone, names),
    recordByline: (
      <DotValues
        values={[
          selected.title !== streamSpaces[selected.space] &&
            (names?.space ?? streamSpaces[selected.space]),
          selected.time,
          selected.key,
        ]}
      />
    ),
    actions: [
      ...(isUnseen(selected)
        ? [
            {
              label: "Mark this card seen",
              activate: () => {
                markSeen(changesIn(selected));
              },
            },
          ]
        : []),
      ...(!selected.person
        ? [
            {
              label: `Mute ${selected.author}`,
              activate: () => {
                muteRecord(selected.author);
              },
            },
          ]
        : []),
      ...(goalKey
        ? [
            {
              label: `Mute ${selected.title} updates`,
              activate: () => {
                muteRecord(goalKey);
              },
            },
          ]
        : []),
    ],
    decision: request && {
      request,
      waitingLabel: own
        ? "Waiting on you"
        : "Waiting on " +
          (authority?.assigned.split(" ")[0] ?? "the recipient"),
      outcome: savedSpaceRequest(linkSession, request) ?? held?.outcome,
      decide: canDecide
        ? (verb, answer, _pointer, details) => {
            if (!held)
              writeSpaceAnswer(
                linkSession,
                request,
                state,
                inheritedReader,
                {
                  verb,
                  answer,
                },
                details,
              );
          }
        : undefined,
      onUndo:
        canDecide && held
          ? () => {
              writeSpaceAnswer(linkSession, request, state, inheritedReader);
            }
          : undefined,
    },
    target: {
      href:
        selected.key === "T-19"
          ? `${selected.href}?view=review`
          : selected.href,
      label:
        selected.key === "T-19"
          ? "Review version 2"
          : selected.key?.startsWith("G-")
            ? "View goal"
            : selected.key?.startsWith("T-")
              ? "View task"
              : "View space",
    },
    history: selected.key === "G-1" ? selected.href + "/history" : undefined,
  };
  const visibleMutes = mute.filter((key) =>
    scoped.some(
      (item) =>
        item.key === key || people(item).some((entry) => entry.author === key),
    ),
  );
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
    filter: {
      fields: fields
        .filter(
          (field) =>
            (!scope || field !== "space") &&
            (phone || expanded || field !== "people" || filters.people?.length),
        )
        .map((field) => fieldOptions(readable, field)),
      value: filters,
      onChange: filter,
      expanded,
      onMore: () => {
        setExpanded((current) => !current);
      },
      phoneOpen: state === "phone-filters",
      getCount: (value) =>
        readable.filter((item) => matches(item, value)).length,
    },
    days: grouped(current, true),
    earlierDays: grouped(older.slice(0, earlier), false),
    onSelect: showRecord,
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
    spaces:
      !activity && readable.length
        ? [
            {
              id: "all",
              name: "All spaces",
              mark: <Tile icon={Newspaper} size="sm" />,
              active: !filters.space?.length,
              unseen: false,
              select: () => {
                filter({ ...filters, space: [] });
              },
            },
            ...readableSpaces.map((id) => ({
              id,
              name: streamSpaces[id],
              mark: (
                <Tile icon={spaceIcons[id]} tone={spaceTint[id]} size="sm" />
              ),
              active: filters.space?.includes(id) ?? false,
              unseen:
                !sealed &&
                readable.some(
                  (item) =>
                    item.space === id && !item.pending && isUnseen(item),
                ),
              select: () => {
                filter({ ...filters, space: [id] });
              },
            })),
          ]
        : undefined,
    muted: {
      label: `${String(visibleMutes.length)} muted · Show`,
      open: mutesOpen,
      onOpenChange: setMutesOpen,
      items: visibleMutes.map((id) => ({
        id,
        identity: id.startsWith("G-") ? (
          (scoped.find((item) => item.key === id)?.title ?? id)
        ) : (
          <Actor name={id} />
        ),
        onUnmute: () => {
          setMute((current) => current.filter((item) => item !== id));
        },
      })),
    },
    selected: record,
    listState:
      state === "empty"
        ? "empty"
        : active.length === 0
          ? "no-match"
          : !activity || !more.length
            ? "caught-up"
            : undefined,
    receipt: feedback,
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
              selected={
                view.selected && {
                  ...view.selected,
                  spaceId: scopeKey ?? "crew",
                }
              }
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
