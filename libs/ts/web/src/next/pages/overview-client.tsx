"use client";

import { useTranslations } from "#translator";
import { Avatar, AvatarFallback } from "@lorebay/ui/avatar";
import { AgentMark } from "@lorebay/ui/agent-mark";
import { useFormats, type Formats } from "@lorebay/ui/format";
import { Link } from "@lorebay/ui/link";
import type { Translate } from "@lorebay/ui/messages";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import {
  Activity,
  Coins,
  Folder,
  Hand,
  History,
  Hourglass,
  Newspaper,
  Pin,
  Tag,
  Target,
  Undo2,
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
import {
  overviewQuestionSubject,
  type OverviewQuestionReceipt,
} from "../../views/spaces/spaces/space-overview/overview-widgets";
import { overviewWidgetCode, type OverviewSource } from "../../widgets";
import { newIdempotencyKey } from "../../shell/action-result";
import { addSpaceWidgetToHomeAction } from "../actions/home";
import { answerRequestAction } from "../actions/request";
import { spaceActor } from "./files-data";
import type { OverviewAnswers } from "./overview-data";
import { drawnWidget, pageWidgets } from "./overview-layout";
import { UnpinList } from "./unpin-list";
import type { ConnectCheck, InitialJoin } from "./use-join-control";
import { useLayoutEditor } from "./use-layout-editor";
import { usePhone } from "./use-phone";
import { useSetupCard } from "./use-setup-card";
import { useSources } from "./use-sources";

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
  headline?: string;
  /** The reader's calendar day, as YYYY-MM-DD. */
  today: string;
  /** A new one for each server render, which reads every source again. */
  asOf: number;
  spaceBanner?: ReactNode;
  readOnly?: boolean;
  /** A request stands beside the Overview, so no See all panel does. */
  requestOpen?: boolean;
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
    hasReceipt: false,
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
  const nobody = t("web.spaceOverview.client.nobody");
  const { webBase, space, viewer, today, asOf } = props;
  const router = useRouter();
  const frame = useContext(FrameContext);
  const phone = usePhone();
  const [panel, setPanel] = useState<Panel>();
  const [waitingOpen, setWaitingOpen] = useState(false);
  const [waitingReceipt, setWaitingReceipt] =
    useState<OverviewQuestionReceipt>();
  const [receipt, setReceipt] = useState<string>();
  const [addedToHome, setAddedToHome] = useState<ReadonlySet<string>>(
    () => new Set(),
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
  const leadHold = leadWaiting?.request.hold;
  useEffect(() => {
    if (!leadHold) return;
    const waitMs = Math.max(0, leadHold.untilMs - Date.now());
    const timer = window.setTimeout(() => {
      refresh();
    }, waitMs);
    return () => {
      window.clearTimeout(timer);
    };
  }, [leadHold, refresh]);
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
  const waitingCardVisible = editor.saved.widgets.some(
    ({ kind }) => kind === "waiting_on_people",
  );
  const tasksCardVisible = editor.saved.widgets.some(
    ({ kind }) => kind === "at_work_now",
  );
  const unansweredFailed =
    (unanswered.waiting === "failed" && !waitingCardVisible) ||
    (unanswered.tasks === "failed" && !tasksCardVisible);
  const unansweredNotice = unansweredFailed ? (
    <OutcomeLine outcome={{ kind: "failed" }} onRetry={refresh} />
  ) : undefined;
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
        create: routePath("goals", params),
        listHref: routePath("goals", params),
      },
      empty: !goals.length,
    }),
    waiting: widget(["waiting"], {
      title: t("web.spaceOverview.client.waitingOnPeople"),
      icon: Hand,
      content: waitingBody(t, waiting, viewer),
      empty: !waiting.length,
      panel: "waiting",
    }),
    agents: widget(["tasks", "members"], {
      title: t("web.spaceOverview.client.atWorkNow"),
      icon: Activity,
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
        empty: !(answers.results?.rows.length ?? 0),
      }),
      addToHome: makeAddToHome(
        "latest_results",
        t("web.spaceOverview.client.latestResults"),
      ),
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
    !props.readOnly &&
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
                href: peopleRequestHref(
                  webBase,
                  navigation,
                  leadWaiting.request,
                  leadWaiting.href,
                ),
                actor: leadWaiting.request.askerId ? (
                  <>
                    <AgentMark {...spaceActor(leadWaiting.request.asker)} />
                    <span>
                      {leadWaiting.request.kind === "Question"
                        ? t("web.spaceOverview.overview.asksLabel", {
                            name:
                              leadWaiting.request.askerLabel ??
                              leadWaiting.request.asker,
                          })
                        : (leadWaiting.request.askerLabel ??
                          leadWaiting.request.asker)}
                    </span>
                  </>
                ) : (
                  <>
                    <Avatar size="sm" aria-hidden="true">
                      <AvatarFallback>
                        {Array.from(leadWaiting.request.asker)[0] ?? ""}
                      </AvatarFallback>
                    </Avatar>
                    <span>
                      {leadWaiting.request.kind === "Question"
                        ? t("web.spaceOverview.overview.asksLabel", {
                            name:
                              leadWaiting.request.askerLabel ??
                              leadWaiting.request.asker,
                          })
                        : (leadWaiting.request.askerLabel ??
                          leadWaiting.request.asker)}
                    </span>
                  </>
                ),
                inLayout: waitingCardVisible,
                open: waitingOpen,
                onOpenChange: setWaitingOpen,
                outcome:
                  waitingReceipt ??
                  (() => {
                    const hold = leadWaiting.request.hold;
                    if (!hold) return undefined;
                    const subject = overviewQuestionSubject(
                      props.namespaceId,
                      space.id,
                      leadWaiting.request,
                    );
                    if (!subject) return undefined;
                    return {
                      subject,
                      state: "held" as const,
                      optionId: hold.optionId,
                      outcome: {
                        verb: "Answered",
                        answer: hold.optionLabel,
                      },
                    };
                  })(),
                decide: async (subject, text, optionId) => {
                  const version = leadWaiting.request.answerVersion;
                  if (version === undefined) {
                    throw new Error(
                      t("web.spaceOverview.overview.answerFailed"),
                    );
                  }
                  const result = await answerRequestAction({
                    namespace: props.namespaceId,
                    space: space.id,
                    request: leadWaiting.request.id,
                    version,
                    ...(optionId ? { option: optionId } : { text }),
                    idempotencyKey: newIdempotencyKey(),
                  });
                  if (!result.ok) {
                    throw new Error(
                      result.detail ??
                        t("web.spaceOverview.overview.answerFailed"),
                    );
                  }
                  setWaitingReceipt(
                    optionId
                      ? {
                          subject,
                          state: "held",
                          optionId,
                          outcome: {
                            verb: "Answered",
                            answer: text,
                            message: result.value.say,
                          },
                        }
                      : {
                          subject,
                          state: "settled",
                          outcome: {
                            verb: "Answered",
                            answer: text,
                            message: result.value.say,
                          },
                        },
                  );
                  refresh();
                },
                onUndo: async () => {
                  const version = leadWaiting.request.answerVersion;
                  if (version === undefined) {
                    throw new Error(t("web.spaceOverview.overview.undoFailed"));
                  }
                  const result = await answerRequestAction({
                    namespace: props.namespaceId,
                    space: space.id,
                    request: leadWaiting.request.id,
                    version,
                    undo: true,
                    idempotencyKey: newIdempotencyKey(),
                  });
                  if (!result.ok) {
                    throw new Error(
                      result.detail ??
                        t("web.spaceOverview.overview.undoFailed"),
                    );
                  }
                  setWaitingReceipt(undefined);
                  refresh();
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
