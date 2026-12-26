"use client";

import { useFormats, type Formats } from "@lorebay/ui/format";
import { Link } from "@lorebay/ui/link";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import {
  Activity,
  Folder,
  Hand,
  History,
  Hourglass,
  Newspaper,
  Pin,
  Tag,
} from "lucide-react";
import { useRouter } from "next/navigation";
import { useContext, useEffect, useState, type ReactNode } from "react";

import type { SpaceLayoutAnswer } from "../../api/layouts";
import type { SpaceMemberRole } from "../../api/space-members";
import { routePath, type RouteId } from "../../routes";
import { FrameContext } from "../../shell/frame-context";
import { HoldMove } from "../layouts/moved-address";
import {
  allowedRouteHref,
  followRouteLink,
  type RouteNavigation,
} from "../../shell/route-navigation";
import {
  countPeopleRequestVerbs,
  peopleRequestHref,
} from "../../views/spaces/requests/waiting-on-people/waiting-on-people-view";
import {
  SpaceOverviewView,
  type OverviewWidget,
  type SpaceOverviewViewProps,
} from "../../views/spaces/spaces/space-overview/space-overview-view";
import { overviewWidgets, type OverviewSource } from "../../widgets";
import { spaceActor } from "./files-data";
import type { OverviewAnswers } from "./overview-data";
import { drawnWidget, overviewControls, pageWidgets } from "./overview-layout";
import { UnpinList } from "./unpin-list";
import type { ConnectCheck, InitialJoin } from "./use-join-control";
import { useLayoutEditor } from "./use-layout-editor";
import { usePhone } from "./use-phone";
import { useSetupCard } from "./use-setup-card";
import { useSources } from "./use-sources";

const feedRows = { S: 3, M: 5, L: 8, phone: 3 };
// The span the Deadlines widget draws.
const deadlineDays = 28;
const nobody = "nobody yet";

export type OverviewClientProps = {
  namespaceId: string;
  namespaceName: string;
  personalNamespace: boolean;
  connectCheck: ConnectCheck;
  /** What the card's connect steps start from; read only while the card is due. */
  initialJoin?: InitialJoin;
  setupCardLine?: ReactNode;
  navigation: {
    namespace: string;
    namespaceId?: string;
    released: readonly string[];
    permissions: readonly string[];
    restrictedTo?: readonly string[] | null;
    spaces: RouteNavigation["spaces"];
  };
  webBase: string;
  space: {
    id: string;
    slug: string;
    name: string;
    role: SpaceMemberRole;
    counts: { people: number; agents: number };
  };
  /** The reader's person in this namespace. */
  viewer: { id: string; name: string };
  layout: SpaceLayoutAnswer;
  headline?: string;
  /** The reader's calendar day, as YYYY-MM-DD. */
  today: string;
  /** A new one for each server render, which reads every source again. */
  asOf: number;
  spaceBanner?: ReactNode;
  /** A request stands beside the Overview, so no See all panel does. */
  requestOpen?: boolean;
};

type Panel = "waiting" | "deadlines" | "pinned";

function count(value: number, one: string, many: string) {
  return `${String(value)} ${value === 1 ? one : many}`;
}

function waitingBody(
  rows: OverviewAnswers["waiting"],
  viewer: OverviewClientProps["viewer"],
): OverviewWidget["content"] {
  const oldest = [...rows].sort(
    (a, b) => b.request.minutes - a.request.minutes,
  )[0];
  return {
    type: "waiting",
    reader: viewer.name,
    readerId: viewer.id,
    waitCount: rows.length,
    ownCount: rows.filter(({ waitsOnId }) => waitsOnId === viewer.id).length,
    verbCounts: countPeopleRequestVerbs(rows.map(({ request }) => request)).map(
      ({ verb, count }) => ({ count, label: `to ${verb}` }),
    ),
    blockingCount: rows.filter(({ request }) => request.blocking).length,
    oldestWait: oldest?.request.age,
    others: rows.map(({ request, waitsOnId, href }) => ({
      id: request.id,
      preview: false,
      agent: request.asker,
      q: request.question,
      who: request.assignedTo || nobody,
      whoId: waitsOnId,
      age: request.age,
      minutes: request.minutes,
      request,
      href,
    })),
    actors: Object.fromEntries(
      rows.flatMap(({ request }) =>
        request.askerId
          ? [
              [
                request.askerId,
                {
                  kind: "agent" as const,
                  agent: {
                    ...spaceActor(request.asker),
                    harness: request.askerHarness,
                  },
                },
              ],
            ]
          : [],
      ),
    ),
    shortcuts: false,
    hasReceipt: false,
  };
}

function deadlinesBody(
  waiting: OverviewAnswers["waiting"],
  { viewer, space, today }: OverviewClientProps,
  format: Formats,
): Extract<OverviewWidget["content"], { type: "deadlines" }> {
  const until = new Date(Date.parse(today) + deadlineDays * 86_400_000)
    .toISOString()
    .slice(0, 10);
  const day = new Intl.DateTimeFormat("en-US", {
    month: "short",
    day: "numeric",
    timeZone: "UTC",
  });
  const due = waiting
    .flatMap(({ due, ...row }) =>
      due && due.day >= today && due.day <= until ? [{ ...row, due }] : [],
    )
    .sort(
      (a, b) =>
        a.due.day.localeCompare(b.due.day) ||
        a.due.time.localeCompare(b.due.time),
    );
  const credit = ({ request }: (typeof due)[number]) =>
    request.askerId
      ? { kind: "agent" as const, agent: spaceActor(request.asker) }
      : {
          kind: "person" as const,
          person: {
            name: request.asker,
            initial: Array.from(request.asker)[0] ?? "",
          },
        };
  return {
    type: "deadlines",
    today,
    viewer: viewer.name,
    viewerId: viewer.id,
    records: due.map(({ request, waitsOnId, due }) => ({
      kind: "request",
      id: request.id,
      title: request.question,
      spaceId: space.id,
      asker: request.askerId
        ? { ...spaceActor(request.asker), kind: "agent" }
        : { kind: "person", name: request.asker },
      recipient: request.assignedTo || nobody,
      recipientId: waitsOnId,
      due: due.day,
      time: due.time,
    })),
    rows: due.map((row) => ({
      id: row.request.id,
      title: row.request.question,
      note: `Due ${day.format(new Date(row.due.day))}, ${format.clockTime(row.due.time)} · for ${
        row.waitsOnId === viewer.id ? "you" : row.request.assignedTo || nobody
      }`,
      credit: credit(row),
      href: row.href,
    })),
  };
}

function atWorkData(
  tasks: OverviewAnswers["tasks"] | undefined,
  members: OverviewAnswers["members"],
  { viewer, space }: OverviewClientProps,
) {
  const harness = new Map(
    members.map(({ agent }) => [agent.id, agent.harness]),
  );
  const records = (tasks?.records ?? []).map((record) => ({
    ...record,
    agent: { ...record.agent, harness: harness.get(record.agent.id) },
  }));
  const busy = new Set(records.map(({ agent }) => agent.id));
  const free = tasks?.complete
    ? members.filter(({ agent }) => !busy.has(agent.id))
    : [];
  return {
    records,
    presence: free.map(({ agent, joined }) =>
      joined && tasks?.tasked && !tasks.tasked.includes(agent.id)
        ? { agent, space, state: "joined" as const, age: joined }
        : { agent, space, state: "idle" as const },
    ),
    viewer,
    atLeast: tasks && !tasks.complete,
    counts: tasks?.counts,
    orders: ["group" as const],
  };
}

export function OverviewClient(props: OverviewClientProps) {
  const { webBase, space, viewer, today, asOf } = props;
  const router = useRouter();
  const frame = useContext(FrameContext);
  const phone = usePhone();
  const [panel, setPanel] = useState<Panel>();
  // A request can open without `onNavigate`, from search or history.
  if (props.requestOpen && panel) setPanel(undefined);
  const navigation: RouteNavigation = {
    ...props.navigation,
    released: new Set(props.navigation.released),
    permissions: new Set(props.navigation.permissions),
    onNavigate: (href) => {
      setPanel(undefined);
      if (frame?.navigate) void frame.navigate(href);
      else router.push(href);
    },
  };
  const { namespace } = props.navigation;
  const getStarted = useSetupCard(props, navigation, phone);
  const params = { namespace, space: space.slug };
  const editor = useLayoutEditor({
    layout: props.layout,
    namespace: props.namespaceId,
    space: space.id,
    released: navigation.released,
    onEdit: () => {
      setPanel(undefined);
    },
  });
  const holdMove = useContext(HoldMove);
  const editingLayout = editor.editing;
  useEffect(
    () => (editingLayout ? holdMove() : undefined),
    [editingLayout, holdMove],
  );
  // The editor offers every widget, so its gallery and added ones need their sources.
  const read = editor.editing
    ? Object.keys(overviewWidgets)
    : editor.saved.widgets.map(({ kind }) => kind);
  // The card's waiting line and its panel need requests, whatever the layout holds.
  if (getStarted.setup || panel === "waiting") read.push("waiting_on_people");
  const readAt = new URL(
    "web/overview-data",
    new URL(webBase.replace(/\/?$/u, "/")),
  );
  const addresses = new Map<OverviewSource, string>(
    read
      .flatMap((kind) => drawnWidget(kind, navigation.released)?.sources ?? [])
      .map((source) => [
        source,
        `${readAt.href}?${new URLSearchParams({ namespace: props.namespaceId, space: space.id, source }).toString()}`,
      ]),
  );
  const { answers, unanswered, refresh } = useSources<OverviewAnswers>(
    addresses,
    asOf,
  );

  function widget(
    sources: readonly OverviewSource[],
    ready: Pick<OverviewWidget, "title" | "icon" | "content" | "empty"> & {
      panel?: Panel;
    },
  ): OverviewWidget {
    const { panel: opens, ...shown } = ready;
    if (sources.some((source) => unanswered[source] === "failed"))
      return { ...shown, empty: true, retry: refresh };
    if (sources.some((source) => unanswered[source] === "loading"))
      return { ...shown, empty: true, loading: true };
    return {
      ...shown,
      open:
        opens && !shown.empty
          ? () => {
              setPanel(opens);
            }
          : undefined,
    };
  }

  const waiting = answers.waiting ?? [];
  const own = waiting.filter(({ waitsOnId }) => waitsOnId === viewer.id);
  const only = own.length === 1 ? own[0] : undefined;
  const onlyHref =
    only && peopleRequestHref(webBase, navigation, only.request, only.href);
  const waitingLine: SpaceOverviewViewProps["waitingLine"] = own.length
    ? onlyHref
      ? { count: 1, href: onlyHref }
      : {
          count: own.length,
          onOpen: () => {
            setPanel("waiting");
          },
        }
    : undefined;
  const format = useFormats();
  const deadlines = deadlinesBody(waiting, props, format);
  const atWork = atWorkData(answers.tasks, answers.members ?? [], props);
  const pins = answers.pins ?? [];
  const feed = answers.feed ?? [];
  const feedSize =
    pageWidgets(editor.saved.widgets, navigation.released).find(
      ({ kind }) => kind === "feed",
    )?.size ?? "M";
  const seeFeed = { href: routePath("space_feed", params) };
  const widgets: Record<string, OverviewWidget> = {
    waiting: widget(["waiting"], {
      title: "Waiting on people",
      icon: Hand,
      content: waitingBody(waiting, viewer),
      empty: !waiting.length,
      panel: "waiting",
    }),
    agents: widget(["tasks", "members"], {
      title: "At work now",
      icon: Activity,
      content: {
        type: "agents",
        data: {
          ...atWork,
          seeAll: { href: routePath("tasks", params) },
          seeAllLabel: "See all tasks",
        },
      },
      empty: false,
    }),
    results: widget(["results"], {
      title: "Latest results",
      icon: Folder,
      content: {
        type: "results",
        data: {
          results: answers.results?.rows ?? [],
          atLeast: answers.results && !answers.results.complete,
          today,
          arrivals: false,
          readerId: viewer.id,
          spaceId: space.id,
          orders: ["newest-delivered", "for-me-first"],
          seeAll: { href: routePath("files", params) },
        },
      },
      empty: false,
    }),
    changes: widget(["seen"], {
      title: "Since you looked",
      icon: History,
      content: {
        type: "since",
        data: {
          space,
          changes: answers.seen
            ? [{ id: space.id, name: space.name, counts: answers.seen }]
            : [],
          orders: [],
          seeAll: seeFeed,
        },
      },
      empty: false,
    }),
    feed: widget(["feed"], {
      title: "Feed",
      icon: Newspaper,
      content: {
        type: "rows",
        empty: "Nothing happened yet",
        rows: feed,
        limit: feedRows[phone ? "phone" : feedSize],
        seeAll: seeFeed,
      },
      empty: !feed.length,
    }),
    deadlines: widget(["waiting"], {
      title: "Deadlines",
      icon: Hourglass,
      content: deadlines,
      empty: !deadlines.records.length,
      panel: "deadlines",
    }),
    pinned: widget(["pins"], {
      title: "Pinned",
      icon: Pin,
      content: {
        type: "pinned",
        data: {
          context: { page: "space", spaceId: space.id },
          pins,
          seeAll: pins.length
            ? {
                onClick: () => {
                  setPanel("pinned");
                },
              }
            : undefined,
        },
      },
      empty: false,
      panel: pins.length ? "pinned" : undefined,
    }),
  };

  function link(route: RouteId) {
    return allowedRouteHref(
      webBase,
      navigation,
      routePath(route, params),
      route,
      { spaceId: space.id, params },
    );
  }
  const members = link("space_members");
  const people = count(space.counts.people, "person", "people");
  const shown = panel && widgets[panel];
  // An open panel must not turn into an empty list when its source fails.
  const failure = shown?.retry && (
    <OutcomeLine outcome={{ kind: "failed" }} onRetry={shown.retry} />
  );
  // The waiting panel says so itself, so it stays over the page.
  const unread = panel !== "waiting" &&
    (shown?.retry ?? shown?.loading) && { title: shown.title, body: failure };
  const record: SpaceOverviewViewProps["record"] =
    unread ||
    (panel && {
      title: shown?.title ?? "",
      widgetKind: panel,
      people:
        panel === "waiting"
          ? {
              failure,
              records: waiting.map((row) => ({
                request: row.request,
                person:
                  row.waitsOnId === viewer.id
                    ? "You"
                    : row.request.assignedTo || nobody,
                personId: row.waitsOnId,
                canDecide: row.canDecide,
                href: row.href,
              })),
              readerId: viewer.id,
              actors: Object.fromEntries(
                waiting.map(({ request, waitsOnId }) => {
                  const name = request.assignedTo || nobody;
                  return [waitsOnId ?? name, { name, type: "person" as const }];
                }),
              ),
              spaces: {
                [space.id]: {
                  name: space.name,
                  href: routePath("space", params),
                },
              },
            }
          : undefined,
    });

  // Drawn only in Edit layout, and kept for someone who loses the role there, to say why.
  const unpinList =
    navigation.released.has("pins") &&
    (answers.pins ? (
      <UnpinList
        namespace={props.namespaceId}
        space={space}
        pins={answers.pins}
        phone={phone}
        say={getStarted.say}
        reread={getStarted.reread}
      />
    ) : (
      unanswered.pins === "failed" && (
        <OutcomeLine outcome={{ kind: "failed" }} onRetry={refresh} />
      )
    ));

  return (
    <>
      <SpaceOverviewView
        navigation={navigation}
        setup={getStarted.setup}
        onDismissSetup={getStarted.dismiss}
        webBase={webBase}
        namespace={namespace}
        spaceId={space.id}
        spaceSlug={space.slug}
        spaceRole={space.role}
        phone={phone}
        state="ready"
        title={space.name}
        mark={{ icon: Tag, tone: "tint-1" }}
        counts={
          <span>
            {members ? (
              <Link
                href={members}
                onClick={(event) => {
                  followRouteLink(event, members, navigation.onNavigate);
                }}
              >
                {people}
              </Link>
            ) : (
              people
            )}{" "}
            · {count(space.counts.agents, "agent", "agents")}
          </span>
        }
        headline={props.headline}
        spaceBanner={props.spaceBanner}
        setupCardLine={props.setupCardLine}
        waitingLine={waitingLine}
        layout={editor.layout(unpinList)}
        controls={overviewControls}
        widgets={widgets}
        record={record}
        onCloseRecord={() => {
          setPanel(undefined);
        }}
      />
      {getStarted.aside}
    </>
  );
}
