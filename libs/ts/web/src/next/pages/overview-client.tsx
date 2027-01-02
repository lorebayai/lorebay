"use client";

import { personInitials } from "@lorebay/ui/person-initials";
import { useLocale, useTimeZone, useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { useFormats, type Formats } from "@lorebay/ui/format";
import { Link } from "@lorebay/ui/link";
import type { Translate } from "@lorebay/ui/messages";
import { Notice } from "@lorebay/ui/notice";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { requestAddress } from "@lorebay/ui/widget-content";
import {
  Bot,
  Coins,
  Flag,
  History,
  Hourglass,
  Image,
  Newspaper,
  Pin,
  Tag,
  Target,
  Undo2,
  Users,
} from "lucide-react";
import { useRouter } from "next/navigation";
import {
  useContext,
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";

import type { SpaceLayoutAnswer } from "../../api/layouts";
import type { SpaceMemberRole } from "../../api/space-members";
import { routePath, type HintKind, type RouteId } from "../../routes";
import { FrameContext } from "../../shell/frame-context";
import { fileNameKind } from "../../views/spaces/tasks/task-page/files-model";
import { CurrentPageHints, type PageHint } from "../layouts/current-namespace";
import { HoldMove } from "../layouts/moved-address";
import { buildTilePreview } from "./tile-preview-view";
import {
  allowedRouteHref,
  basedRouteHref,
  followRouteLink,
  routeIsVisible,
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
import { overviewWidgetCode, type OverviewSource } from "../../widgets";
import { addSpaceWidgetToHomeAction } from "../actions/home";
import type { KindActor } from "@lorebay/ui/kind-mark";
import { spaceActor } from "./files-data";
import type { OverviewAnswers } from "./overview-data";
import { drawnWidget, pageWidgets } from "./overview-layout";
import { UnpinList } from "./unpin-list";
import type { ConnectCheck, InitialJoin } from "./use-join-control";
import { useLayoutEditor } from "./use-layout-editor";
import { usePhone } from "./use-phone";
import { useSetupCard } from "./use-setup-card";
import { useSources } from "./use-sources";

const requestSources = [
  "waiting",
  "tasks",
  "results",
  "returned",
  "pins",
] as const;
const feedSources = ["feed", "seen"] as const;

const overviewHintSources: Partial<
  Record<HintKind, readonly OverviewSource[]>
> = {
  pins: ["pins"],
  goals: ["goals", "waiting", "returned", "spend"],
  tasks: ["tasks", "waiting", "results", "returned", "pins"],
  requests: requestSources,
  knowledge: ["pins", "knowledgeHealth"],
  files: ["results", "pins"],
  agents: ["members", "tasks", "waiting", "results", "feed", "pins", "spend"],
  figures: ["returned", "spend"],
  feed: feedSources,
  members: [
    "members",
    "goals",
    "waiting",
    "tasks",
    "results",
    "feed",
    "pins",
    "spend",
  ],
  tenant: ["waiting", "results", "feed", "pins"],
};

const feedRows = { S: 3, M: 3, L: 3, phone: 3 };
// The span the Deadlines widget draws.
const deadlineDays = 28;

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
  initialAddedToHome?: readonly string[];
  headline?: string;
  /** The reader's calendar day, as YYYY-MM-DD. */
  today: string;
  spaceBanner?: ReactNode;
  readOnly?: boolean;
  /** A request stands beside the Overview, so no See all panel does. */
  requestOpen?: boolean;
  requestReadAt?: number;
};

type Panel = "waiting" | "deadlines" | "pinned" | "spend" | "returned";

const verbLabelKeys = {
  answer: "web.spaceOverview.client.toAnswer",
  approve: "web.spaceOverview.client.toApprove",
  review: "web.spaceOverview.client.toReview",
  decide: "web.spaceOverview.client.toDecide",
} as const;

function waitingBody(
  t: Translate,
  rows: OverviewAnswers["waiting"],
  viewer: OverviewClientProps["viewer"],
): OverviewWidget["content"] {
  const nobody = t("web.spaceOverview.client.nobody");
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
      ({ verb, count }) => ({
        count,
        label: t(verbLabelKeys[verb]),
      }),
    ),
    blockingCount: rows.filter(({ request }) => request.blocking).length,
    oldestWait: oldest?.request.age,
    others: rows.map(({ request, waitsOnId, href, targetInRow }) => ({
      id: request.id,
      preview: false,
      agent: request.askerLabel ?? request.asker,
      q: targetInRow ? request.target.title : request.question,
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
                    name: request.askerLabel ?? request.asker,
                    harness: request.askerHarness,
                  },
                },
              ],
            ]
          : [],
      ),
    ),
    shortcuts: false,
  };
}

function deadlinesBody(
  t: Translate,
  waiting: OverviewAnswers["waiting"],
  { viewer, space, today }: OverviewClientProps,
  format: Formats,
): Extract<OverviewWidget["content"], { type: "deadlines" }> {
  const nobody = t("web.spaceOverview.client.nobody");
  const until = new Date(Date.parse(today) + deadlineDays * 86_400_000)
    .toISOString()
    .slice(0, 10);
  const due = waiting
    .flatMap(({ due, ...row }) =>
      due && due.day >= today && due.day <= until ? [{ ...row, due }] : [],
    )
    .sort(
      (a, b) =>
        format.compare(a.due.day, b.due.day) ||
        format.compare(a.due.time, b.due.time),
    );
  const credit = ({ request }: (typeof due)[number]) =>
    request.askerId
      ? {
          kind: "agent" as const,
          agent: {
            ...spaceActor(request.asker),
            name: request.askerLabel ?? request.asker,
          },
        }
      : {
          kind: "person" as const,
          person: {
            name: request.asker,
            initial: personInitials(request.asker, 1),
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
        ? {
            ...spaceActor(request.asker),
            name: request.askerLabel ?? request.asker,
            kind: "agent",
          }
        : { kind: "person", name: request.asker },
      recipient: request.assignedTo || nobody,
      recipientId: waitsOnId,
      due: due.day,
      time: due.time,
    })),
    rows: due.map((row) => {
      const values = {
        day: format.monthDay(row.due.day),
        time: format.clockTime(row.due.time),
      };
      return {
        id: row.request.id,
        title: row.request.question,
        note:
          row.waitsOnId === viewer.id
            ? t("web.spaceOverview.client.deadlineDueForYou", values)
            : t("web.spaceOverview.client.deadlineDueForPerson", {
                ...values,
                who: row.request.assignedTo || nobody,
              }),
        credit: credit(row),
        href: row.href,
      };
    }),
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
    orders: ["group" as const],
  };
}

export function OverviewClient(props: OverviewClientProps) {
  const t = useTranslations();
  const locale = useLocale();
  const timeZone = useTimeZone();
  const nobody = t("web.spaceOverview.client.nobody");
  const { webBase, space, viewer, today } = props;
  const router = useRouter();
  const frame = useContext(FrameContext);
  const registerPageHints = useContext(CurrentPageHints);
  const phone = usePhone();
  const [panel, setPanel] = useState<Panel>();
  const [receipt, setReceipt] = useState<string>();
  const [addedToHome, setAddedToHome] = useState<ReadonlySet<string>>(
    () => new Set(props.initialAddedToHome),
  );
  const [addingToHome, setAddingToHome] = useState<ReadonlySet<string>>(
    () => new Set(),
  );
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
    readOnly: props.readOnly,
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
  // In Edit layout, fetch only what the current draft draws, not absent gallery entries.
  const read = editor.editing
    ? editor.draftKinds.flatMap((view) => overviewWidgetCode(view) ?? [])
    : editor.saved.widgets.map(({ kind }) => kind);
  // The waiting line and its panel need requests whenever released, whatever the layout holds.
  if (
    getStarted.setup ||
    panel === "waiting" ||
    navigation.released.has("space_pages")
  )
    read.push("waiting_on_people");
  // Failed tasks are shown on every Overview where the reader can view tasks.
  if (routeIsVisible(navigation, "tasks")) read.push("at_work_now");
  // The editor's Unpin list needs pins, whatever the draft layout holds.
  if (editor.editing && navigation.released.has("pins")) read.push("pinned");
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
  const { answers, unanswered, reread, rereadAll } =
    useSources<OverviewAnswers>(addresses, `${locale} ${timeZone ?? "UTC"}`);
  const requestReadAt = props.requestReadAt;
  const lastRequestReadAt = useRef(requestReadAt);
  const rereadRequest = useEffectEvent(() => {
    reread([...requestSources, ...feedSources]);
  });
  useLayoutEffect(() => {
    const previous = lastRequestReadAt.current;
    lastRequestReadAt.current = requestReadAt;
    if (
      previous !== undefined &&
      requestReadAt !== undefined &&
      requestReadAt !== previous
    )
      rereadRequest();
  }, [requestReadAt]);
  const onHint = useEffectEvent(({ kind, scopes }: PageHint) => {
    if (scopes.every(({ scope }) => scope === "switcher")) return false;
    if (kind === "spaces") rereadAll();
    const sources = overviewHintSources[kind];
    if (sources) reread(sources);
    return (
      kind === "agents" ||
      (Boolean(props.requestOpen) &&
        (kind === "requests" ||
          kind === "tasks" ||
          kind === "goals" ||
          kind === "files"))
    );
  });
  const onResync = useEffectEvent(() => {
    rereadAll();
  });
  useLayoutEffect(
    () =>
      registerPageHints?.({
        onHint: (hint) => onHint(hint),
        onResync: () => {
          onResync();
        },
      }),
    [registerPageHints],
  );
  const rereadPins = () => {
    reread(["pins"]);
  };

  function widget(
    sources: readonly OverviewSource[],
    ready: Pick<OverviewWidget, "title" | "icon" | "content" | "empty"> & {
      panel?: Panel;
    },
  ): OverviewWidget {
    const { panel: opens, ...shown } = ready;
    if (sources.some((source) => unanswered[source] === "failed"))
      return {
        ...shown,
        empty: true,
        retry: () => {
          reread(sources);
        },
      };
    if (
      sources.some(
        (source) => !addresses.has(source) || unanswered[source] === "loading",
      )
    )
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

  const goals = answers.goals ?? [];
  const returned = answers.returned ?? [];
  const spend = answers.spend ?? { days: [], records: [] };
  const canManageAgents = Boolean(navigation.permissions?.has("manage_agents"));
  const canOpenAgents = routeIsVisible(navigation, "agent");
  const spendRecords = spend.records.map((record) => {
    const id = record.agentId;
    const agentHref =
      canOpenAgents && id && (record.sponsorId === viewer.id || canManageAgents)
        ? allowedRouteHref(
            webBase,
            navigation,
            routePath("agent", { name: id }),
            "agent",
            { spaceId: space.id, params: { name: id } },
          )
        : undefined;
    return { ...record, agentHref };
  });
  const waiting = answers.waiting ?? [];
  const own = waiting.filter(({ waitsOnId }) => waitsOnId === viewer.id);
  const leadWaiting = own[0];
  const inboxBase = allowedRouteHref(
    webBase,
    navigation,
    basedRouteHref(webBase, "inbox"),
    "inbox",
    { selectNamespace: true },
  );
  const leadInboxHref =
    leadWaiting && inboxBase
      ? requestAddress({
          id: leadWaiting.request.id,
          target: { href: inboxBase },
        })
      : undefined;
  const makeAddToHome = (
    homeCode: "latest_results" | "since_you_looked" | "feed",
    title: string,
  ) => {
    if (
      props.readOnly ||
      !navigation.released.has("home") ||
      addedToHome.has(homeCode) ||
      addingToHome.has(homeCode)
    )
      return undefined;
    return () => {
      setAddingToHome((prev) => new Set([...prev, homeCode]));
      void addSpaceWidgetToHomeAction({
        namespace: props.namespaceId,
        kind: homeCode,
        from_space: space.id,
      })
        .then((result) => {
          if (result.ok) {
            setAddedToHome((prev) => new Set([...prev, homeCode]));
            setReceipt(
              result.alreadyExists
                ? t("web.spaceOverview.overview.alreadyOnHome", {
                    widget: title,
                  })
                : t("web.spaceOverview.overview.addedToHome", {
                    widget: title,
                  }),
            );
          } else {
            setReceipt(
              t("web.spaceOverview.overview.addToHomeFailed", {
                widget: title,
              }),
            );
          }
        })
        .catch(() => {
          setReceipt(
            t("web.spaceOverview.overview.addToHomeFailed", {
              widget: title,
            }),
          );
        })
        .finally(() => {
          setAddingToHome((prev) => {
            const next = new Set(prev);
            next.delete(homeCode);
            return next;
          });
        });
    };
  };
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
  const visibleKinds = editor.editing
    ? editor.draftKinds
    : pageWidgets(editor.saved.widgets, navigation.released).map(
        ({ kind }) => kind,
      );
  const mandatoryCards = [
    ["waiting", "waiting", t("web.spaceOverview.client.waitingOnPeople")],
    ["tasks", "agents", t("web.spaceOverview.client.atWorkNow")],
  ] as const;
  const missingReads = mandatoryCards.filter(
    ([source, kind]) =>
      unanswered[source] === "failed" && !visibleKinds.includes(kind),
  );
  const unansweredNotice =
    missingReads.length > 0 &&
    missingReads.map(([source, , title]) => (
      <Notice key={source} tone="danger" role="alert">
        <span>
          {t("web.spaceOverview.client.cardLoadFailed", { card: title })}
        </span>
        <Button
          variant="ghost"
          size="sm"
          onClick={() => {
            reread([source]);
          }}
        >
          {t("web.spaceOverview.client.loadAgain")}
        </Button>
      </Notice>
    ));
  const failedHref =
    answers.tasks && answers.tasks.failedCount > 0
      ? allowedRouteHref(
          webBase,
          navigation,
          `${routePath("tasks", params)}?state=failed`,
          "tasks",
          { spaceId: space.id, params },
        )
      : undefined;
  const format = useFormats();
  const deadlines = deadlinesBody(t, waiting, props, format);
  const atWork = atWorkData(answers.tasks, answers.members ?? [], props);
  const pins = answers.pins ?? [];
  const feed = answers.feed ?? [];
  const health = answers.knowledgeHealth;
  const isViewer = space.role === "viewer";
  const healthDrift = isViewer ? undefined : health?.driftCounts;
  const healthHasFlags = Boolean(
    health &&
    (health.counts.brokenLinks > 0 ||
      health.counts.reviewDatesPassed > 0 ||
      (healthDrift?.changedSinceMarkedUpToDate ?? 0) > 0 ||
      (healthDrift?.orphaned ?? 0) > 0 ||
      (healthDrift?.unused ?? 0) > 0),
  );
  const feedSize =
    pageWidgets(editor.saved.widgets, navigation.released).find(
      ({ kind }) => kind === "feed",
    )?.size ?? "M";
  const seeFeed = { href: routePath("space_feed", params) };
  const widgets: Record<string, OverviewWidget> = {
    goals: widget(["goals"], {
      title: t("web.spaceOverview.client.goals"),
      icon: Target,
      content: {
        type: "goals",
        goals,
        day: today,
        spaces: [{ id: space.id, name: space.name, href: "" }],
        create: `${routePath("goals", params)}?new=1`,
        listHref: routePath("goals", params),
      },
      empty: !goals.length,
    }),
    waiting: widget(["waiting"], {
      title: t("web.spaceOverview.client.waitingOnPeople"),
      icon: Users,
      content: waitingBody(t, waiting, viewer),
      empty: !waiting.length,
      panel: "waiting",
    }),
    agents: widget(["tasks", "members"], {
      title: t("web.spaceOverview.client.atWorkNow"),
      icon: Bot,
      content: {
        type: "agents",
        data: {
          ...atWork,
          seeAll: { href: routePath("tasks", params) },
          seeAllLabel: t("web.spaceOverview.client.seeAllTasks"),
        },
      },
      empty: !atWork.records.length && !atWork.presence.length,
    }),
    results: {
      ...widget(["results"], {
        title: t("web.spaceOverview.client.latestResults"),
        icon: Image,
        content: {
          type: "results",
          data: {
            results: (answers.results?.rows ?? []).map((row) => {
              const previewsReleased =
                answers.results?.previewsReleased ?? false;
              const isLink = row.fileKindRaw === "link";
              const legacyCover = {
                kind: isLink ? ("link" as const) : fileNameKind(row.fileName),
              };
              const preview = buildTilePreview({
                entry: row.tilePreview,
                previewsReleased,
                kind: row.fileKindRaw,
                name: row.fileName,
                size: row.file.facts,
                webBase,
                namespaceId: props.namespaceId,
                renderedPx: 240,
                sizes: "(min-width: 1024px) 240px, 50vw",
                legacyCover,
              });
              return {
                ...row,
                file: {
                  ...row.file,
                  preview,
                },
              };
            }),
            atLeast: answers.results && !answers.results.complete,
            today,
            arrivals: false,
            readerId: viewer.id,
            spaceId: space.id,
            orders: ["newest-delivered", "for-me-first"],
            seeAll: { href: routePath("files", params) },
          },
        },
        empty: !(answers.results?.rows.length ?? 0),
      }),
      addToHome: makeAddToHome(
        "latest_results",
        t("web.spaceOverview.client.latestResults"),
      ),
      addedToHome: addedToHome.has("latest_results"),
      addingToHome: addingToHome.has("latest_results"),
    },
    returned: widget(["returned"], {
      title: t("web.spaceOverview.client.returnedAndFailed"),
      icon: Undo2,
      content: {
        type: "returned",
        data: {
          records: returned,
          seeAll: { href: `${routePath("tasks", params)}?view=outcomes` },
        },
      },
      empty: !returned.length,
      panel: returned.length ? "returned" : undefined,
    }),
    spend: widget(["spend"], {
      title: t("web.spaceOverview.client.agentSpend"),
      icon: Coins,
      content: {
        type: "spend",
        data: {
          days: spend.days,
          records: spendRecords,
          seeAll: spendRecords.length
            ? {
                onClick: () => {
                  setPanel("spend");
                },
              }
            : undefined,
        },
      },
      empty: !spendRecords.length,
      panel: spendRecords.length ? "spend" : undefined,
    }),
    changes: {
      ...widget(["seen"], {
        title: t("web.spaceOverview.client.sinceYouLooked"),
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
        empty:
          !answers.seen ||
          Object.values(answers.seen).every((count) => count === 0),
      }),
      addToHome: makeAddToHome(
        "since_you_looked",
        t("web.spaceOverview.client.sinceYouLooked"),
      ),
      addedToHome: addedToHome.has("since_you_looked"),
      addingToHome: addingToHome.has("since_you_looked"),
    },
    feed: {
      ...widget(["feed"], {
        title: t("web.spaceOverview.client.feed"),
        icon: Newspaper,
        content: {
          type: "rows",
          empty: t("web.spaceOverview.client.nothingHappenedYet"),
          rows: feed,
          limit: feedRows[phone ? "phone" : feedSize],
          seeAll: seeFeed,
        },
        empty: !feed.length,
      }),
      addToHome: makeAddToHome("feed", t("web.spaceOverview.client.feed")),
      addedToHome: addedToHome.has("feed"),
      addingToHome: addingToHome.has("feed"),
    },
    deadlines: widget(["waiting"], {
      title: t("web.spaceOverview.client.deadlines"),
      icon: Hourglass,
      content: deadlines,
      empty: !deadlines.records.length,
      panel: "deadlines",
    }),
    pinned: widget(["pins"], {
      title: t("web.spaceOverview.client.pinned"),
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
      empty: !pins.length,
      panel: pins.length ? "pinned" : undefined,
    }),
    knowledgeHealth: widget(["knowledgeHealth"], {
      title: t("web.spaceOverview.client.knowledgeHealth"),
      icon: Flag,
      content: {
        type: "knowledgeHealth",
        data: {
          space: { id: space.id, name: space.name },
          counts: health?.counts ?? {
            brokenLinks: 0,
            reviewDatesPassed: 0,
          },
          driftCounts: healthDrift,
          entries: health?.entries ?? [],
          totalFlagged: health?.totalFlagged,
          viewer: isViewer,
          seeAll: {
            href: routePath("knowledge", { ...params, path: "health" }),
          },
        },
      },
      empty: !healthHasFlags,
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
                    ? t("web.spaceOverview.client.you")
                    : row.request.assignedTo || nobody,
                personId: row.waitsOnId,
                canDecide: row.canDecide,
                href: row.href,
              })),
              readerId: viewer.id,
              actors: Object.fromEntries(
                waiting.flatMap(({ request, waitsOnId }) => {
                  const name = request.assignedTo || nobody;
                  const entries: [string, KindActor][] = [
                    [waitsOnId ?? name, { name, type: "person" }],
                  ];
                  if (request.askerId)
                    entries.push([
                      request.askerId,
                      {
                        name: request.askerLabel ?? request.asker,
                        type: "agent",
                        tint: spaceActor(request.asker).tint,
                        initial: spaceActor(request.asker).letter,
                      },
                    ]);
                  return entries;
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
    !props.readOnly &&
    navigation.released.has("pins") &&
    (answers.pins ? (
      <UnpinList
        namespace={props.namespaceId}
        space={space}
        pins={answers.pins}
        phone={phone}
        say={getStarted.say}
        reread={rereadPins}
      />
    ) : (
      unanswered.pins === "failed" && (
        <OutcomeLine outcome={{ kind: "failed" }} onRetry={rereadPins} />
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
        namespaceId={props.namespaceId}
        spaceId={space.id}
        spaceSlug={space.slug}
        spaceRole={space.role}
        readOnly={props.readOnly}
        phone={phone}
        state="ready"
        title={space.name}
        mark={{ icon: Tag, tone: "tint-1" }}
        counts={
          <span>
            {members
              ? t.rich("web.spaceOverview.client.spaceCounts", {
                  people: space.counts.people,
                  agents: space.counts.agents,
                  members: (chunks) => (
                    <Link
                      href={members}
                      onClick={(event) => {
                        followRouteLink(event, members, navigation.onNavigate);
                      }}
                    >
                      {chunks}
                    </Link>
                  ),
                })
              : t("web.spaceOverview.client.spaceCountsPlain", {
                  people: space.counts.people,
                  agents: space.counts.agents,
                })}
          </span>
        }
        headline={props.headline}
        spaceBanner={props.spaceBanner}
        setupCardLine={props.setupCardLine}
        waitingLine={waitingLine}
        waiting={
          leadWaiting
            ? {
                request: leadWaiting.request,
                href:
                  leadInboxHref ??
                  peopleRequestHref(
                    webBase,
                    navigation,
                    leadWaiting.request,
                    leadWaiting.href,
                  ),
                inboxHref: leadInboxHref,
                actor: {
                  name:
                    leadWaiting.request.askerLabel ?? leadWaiting.request.asker,
                  bareName: leadWaiting.request.asker,
                  harness: leadWaiting.request.askerHarness,
                  isAgent: Boolean(leadWaiting.request.askerId),
                  tone: leadWaiting.request.askerId
                    ? spaceActor(leadWaiting.request.asker).tone
                    : undefined,
                },
              }
            : undefined
        }
        failedTasks={
          answers.tasks && answers.tasks.failedCount > 0 && failedHref
            ? {
                count: answers.tasks.failedCount,
                href: failedHref,
              }
            : undefined
        }
        unansweredNotice={unansweredNotice}
        receipt={receipt}
        layout={editor.layout(unpinList)}
        widgets={widgets}
        record={record}
        onCloseRecord={() => {
          setPanel(undefined);
        }}
      />
      {!props.readOnly && getStarted.aside}
    </>
  );
}
