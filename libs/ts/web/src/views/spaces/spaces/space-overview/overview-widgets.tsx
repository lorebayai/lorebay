import { useTranslations } from "#translator";
import { useState, type ComponentProps, type ReactNode } from "react";
import { AgentMark } from "@lorebay/ui/agent-mark";
import { AgentSpend, type AgentSpendProps } from "@lorebay/ui/agent-spend";
import {
  AtWorkNow,
  type AtWorkNowProps,
  type AtWorkNowRecord,
} from "@lorebay/ui/at-work-now";
import { Avatar, AvatarFallback } from "@lorebay/ui/avatar";
import { Button } from "@lorebay/ui/button";
import { Deadlines, type DeadlineRecord } from "@lorebay/ui/deadlines";
import { HomeGoals } from "@lorebay/ui/goals";
import {
  KnowledgeHealth,
  KnowledgeOverviewSummary,
  type KnowledgeHealthProps,
} from "@lorebay/ui/knowledge-health";
import {
  LatestResults,
  type LatestResultsProps,
} from "@lorebay/ui/latest-results";
import { LiveNow, type LiveNowProps } from "@lorebay/ui/live-now";
import { personInitials } from "@lorebay/ui/person-initials";
import { Pinned, type PinnedProps } from "@lorebay/ui/pinned";
import {
  ReturnedAndFailed,
  type ReturnedAndFailedGoalProps,
} from "@lorebay/ui/returned-and-failed";
import {
  SinceYouLooked,
  type SinceYouLookedProps,
} from "@lorebay/ui/since-you-looked";
import { Skeleton } from "@lorebay/ui/skeleton";
import { StateChip, type StateChipTone } from "@lorebay/ui/state-chip";
import { Count, Rows } from "@lorebay/ui/widget-content";
import { WidgetFrame, type WidgetFrameProps } from "@lorebay/ui/widget-frame";
import { ChevronRight, type LucideIcon } from "lucide-react";
import type { ChapterActor } from "@lorebay/ui/goal-history-list";
import { useFormats } from "@lorebay/ui/format";
import { isReleased } from "../../../../capabilities";
import { routePath, type RouteId } from "../../../../routes";
import {
  allowedRouteHref,
  allowedSourceHref,
  followRouteLink,
  routeIsVisible,
  type RouteNavigation,
} from "../../../../shell/route-navigation";
import { peopleRequestHref } from "../../requests/waiting-on-people/waiting-on-people-view";
import { requestTargetHref } from "../../requests/request-target";
import { type Request } from "../../requests/request";
import css from "../space-content.module.css";
type SeeAllTarget =
  { href: string; onClick?: never } | { onClick: () => void; href?: never };
type SummaryRow = {
  id: string;
  title: string;
  note?: string;
  actor?: ChapterActor;
  credit?: ChapterActor;
  status?: { label: string; tone?: StateChipTone };
  open?: () => void;
  href?: string;
};

type Waiting = {
  type: "waiting";
  reader: string;
  /** Decides with each row's `whoId` which rows are the reader's, whatever the names. */
  readerId?: string;
  waitCount: number;
  ownCount: number;
  verbCounts: readonly { count: number; label: string }[];
  blockingCount: number;
  oldestWait?: string;
  question?: Request;
  chatHint?: string;
  reviewRequest?: Request;
  reviewHref?: string;
  order?: "yours-first" | "person";
  onOrderChange?: (order: "yours-first" | "person") => void;
  others: readonly {
    id: string;
    preview: boolean;
    agent: string;
    q: string;
    who: string;
    age: string;
    minutes?: number;
    /** The recipient's ID. */
    whoId?: string;
    /** The request behind the row, which makes the row a link to it. */
    request?: Request;
    /** The request's own address, where it has one. */
    href?: string;
  }[];
  actors: Readonly<Record<string, ChapterActor | undefined>>;
  shortcuts: boolean;
};
export type OverviewBody =
  | {
      type: "goals";
      goals: ComponentProps<typeof HomeGoals>["goals"];
      spaces: ComponentProps<typeof HomeGoals>["spaces"];
      day: string;
      create?: string;
      listHref?: string;
      onCreate?: () => void;
      onOpen?: ComponentProps<typeof HomeGoals>["onOpen"];
      order?: "health" | "deadline";
      onOrderChange?: (order: "health" | "deadline") => void;
    }
  | Waiting
  | {
      type: "agents";
      data: Pick<
        AtWorkNowProps,
        | "records"
        | "presence"
        | "days"
        | "viewer"
        | "onOpen"
        | "seeAll"
        | "seeAllLabel"
        | "counts"
        | "order"
        | "orders"
        | "defaultOrder"
        | "onOrderChange"
      >;
    }
  | {
      type: "returned";
      data: Pick<
        ReturnedAndFailedGoalProps,
        "records" | "seeAll" | "order" | "defaultOrder" | "onOrderChange"
      >;
    }
  | {
      type: "live";
      data: Pick<
        LiveNowProps,
        | "items"
        | "viewer"
        | "scopeIds"
        | "initialNow"
        | "onOpen"
        | "seeAll"
        | "order"
        | "defaultOrder"
        | "onOrderChange"
      >;
      requests?: Readonly<Record<string, Request>>;
    }
  | {
      type: "results";
      data: Pick<
        LatestResultsProps,
        | "results"
        | "historicalArrivals"
        | "arrivals"
        | "today"
        | "atLeast"
        | "readerId"
        | "spaceId"
        | "state"
        | "seeAll"
        | "order"
        | "orders"
        | "defaultOrder"
        | "onOrderChange"
      >;
    }
  | {
      type: "pinned";
      data: Pick<PinnedProps, "context" | "pins" | "seeAll" | "onUnpin">;
    }
  | {
      type: "knowledge";
      summary?: ComponentProps<typeof KnowledgeOverviewSummary>;
    }
  | {
      type: "knowledgeHealth";
      data: Omit<
        KnowledgeHealthProps,
        "state" | "menu" | "headingLevel" | "onTitleOpen"
      >;
    }
  | {
      type: "deadlines";
      today: string;
      viewer: string;
      viewerId?: string;
      records: readonly DeadlineRecord[];
      rows: readonly SummaryRow[];
    }
  | {
      type: "rows";
      rows: readonly SummaryRow[];
      empty: string;
      count?: number;
      limit?: number;
      /** See all, to the space's Feed. */
      seeAll?: SeeAllTarget;
    }
  | {
      type: "since";
      data: Pick<
        SinceYouLookedProps,
        "changes" | "space" | "orders" | "seeAll"
      >;
    }
  | {
      type: "spend";
      data: Pick<AgentSpendProps, "records" | "days" | "seeAll">;
    };
export type OverviewWidget = {
  title: string;
  icon: LucideIcon;
  content: OverviewBody;
  empty: boolean;
  open?: () => void;
  loading?: boolean;
  retry?: () => void;
  addToHome?: () => void;
  addedToHome?: boolean;
  addingToHome?: boolean;
  headerNotice?: ReactNode;
};

type OverviewScope = {
  base: string;
  navigation: RouteNavigation;
  params: { namespace: string; space: string };
  spaceId: string;
  canWrite: boolean;
  lead: boolean;
};

function navigate(navigation: RouteNavigation, href: string) {
  if (navigation.onNavigate) navigation.onNavigate(href);
  else window.location.assign(href);
}

export function scopeOverviewWidget(
  widget: OverviewWidget,
  scope: OverviewScope,
  kind: string,
): OverviewWidget | undefined {
  const { base, navigation, params, spaceId, canWrite, lead } = scope;
  const released = navigation.released;
  const content = widget.content;
  const data = scopedBody(content);
  if (!data) return;
  return {
    ...widget,
    content: data,
    addToHome: routeIsVisible(navigation, "home")
      ? widget.addToHome
      : undefined,
  };

  function destination(
    href?: string,
    routes?: RouteId | readonly RouteId[],
    extra?: Readonly<Record<string, string>>,
  ) {
    return allowedRouteHref(base, navigation, href, routes, {
      spaceId,
      params: { ...params, ...extra },
    });
  }
  function forRoute(route: RouteId, extra?: Readonly<Record<string, string>>) {
    return destination(routePath(route, { ...params, ...extra }), route, extra);
  }
  function seeAll(
    target: { href?: string; onClick?: () => void } | undefined,
    route: RouteId,
  ) {
    if (!target || !forRoute(route)) return;
    if (target.onClick) return { onClick: target.onClick };
    const href = destination(target.href, route);
    if (href) return { href };
  }
  function scopedRows(rows: readonly SummaryRow[]) {
    return rows.map(({ href, open, ...row }) => {
      const current = href && destination(href);
      return {
        ...row,
        open: href
          ? current
            ? () => {
                if (open) open();
                else navigate(navigation, current);
              }
            : undefined
          : open,
      };
    });
  }
  function scopedBody(body: OverviewBody): OverviewBody | undefined {
    switch (body.type) {
      case "goals": {
        if (!isReleased("space_pages", released)) return;
        const creationAllowed = canWrite && Boolean(forRoute("goals"));
        const create = creationAllowed
          ? destination(body.create, "goals")
          : undefined;
        const listHref = destination(body.listHref ?? body.create, "goals");
        const goalsCanOpen = routeIsVisible(navigation, "goal");
        return {
          ...body,
          create,
          listHref,
          onCreate: creationAllowed ? body.onCreate : undefined,
          goals: body.goals
            .filter((goal) => goal.space === spaceId)
            .map((goal) => ({
              ...goal,
              joinPrompt: canWrite ? goal.joinPrompt : undefined,
            })),
          spaces: body.spaces
            .filter(({ id }) => id === spaceId)
            .flatMap((space) => {
              const href = forRoute("space");
              return href ? [{ ...space, href }] : [];
            }),
          onOpen: goalsCanOpen
            ? (title, detail, href, label) => {
                const target = destination(href, "goal");
                if (!target) return;
                if (body.onOpen) body.onOpen(title, detail, target, label);
                else navigate(navigation, target);
              }
            : undefined,
        };
      }
      case "waiting": {
        const { question, reviewRequest } = body;
        const currentQuestion =
          question?.target.spaceId === spaceId &&
          requestTargetHref(base, navigation, question.target)
            ? question
            : undefined;
        const reviewHref =
          canWrite && reviewRequest?.target.spaceId === spaceId
            ? peopleRequestHref(base, navigation, reviewRequest)
            : undefined;
        return {
          ...body,
          question: currentQuestion,
          others: body.others.map((other) => {
            const { request } = other;
            if (request?.target.spaceId !== spaceId)
              return { ...other, href: undefined };
            // A step-up link decides, so a reader who can't write gets the request's own page.
            const opened = canWrite
              ? request
              : { ...request, requiresStepUp: false, stepUpHref: undefined };
            return {
              ...other,
              href: peopleRequestHref(base, navigation, opened, other.href),
            };
          }),
          reviewHref,
          reviewRequest:
            reviewRequest?.target.spaceId === spaceId
              ? reviewRequest
              : undefined,
        };
      }
      case "agents": {
        const { records, presence, days, onOpen } = body.data;
        return {
          ...body,
          data: {
            ...body.data,
            records: records.filter(({ space }) => space.id === spaceId),
            presence: presence?.filter(({ space }) => space.id === spaceId),
            days: days?.filter((day) => day.spaceId === spaceId),
            onOpen: routeIsVisible(navigation, "task")
              ? (record: AtWorkNowRecord) => {
                  const href =
                    record.space.id === spaceId &&
                    forRoute("task", { key: record.id });
                  if (!href) return;
                  if (onOpen) onOpen(record);
                  else navigate(navigation, href);
                }
              : undefined,
            seeAll: seeAll(body.data.seeAll, "tasks"),
          },
        };
      }
      case "returned":
        return isReleased("returned_failed", released)
          ? {
              ...body,
              data: {
                ...body.data,
                records: body.data.records.filter(
                  (row) => row.spaceId === spaceId,
                ),
                seeAll: seeAll(body.data.seeAll, "tasks"),
              },
            }
          : undefined;
      case "live": {
        if (!isReleased("live_view", released)) return;
        function target(id: string) {
          const request =
            body.type === "live" ? body.requests?.[id] : undefined;
          return request?.target.spaceId === spaceId &&
            (request.targetRequestId ?? request.id) === id
            ? peopleRequestHref(base, navigation, request)
            : undefined;
        }
        return {
          ...body,
          data: {
            ...body.data,
            scopeIds: [spaceId],
            items: body.data.items
              .filter((item) => item.spaceId === spaceId)
              .map((item) => ({
                ...item,
                request: item.request && {
                  ...item.request,
                  canOpen: Boolean(
                    canWrite &&
                    item.request.canOpen !== false &&
                    target(item.request.id),
                  ),
                },
              })),
            onOpen: (item, request) => {
              const href =
                canWrite &&
                item.spaceId === spaceId &&
                request.canOpen &&
                target(request.id);
              if (!href) return;
              if (body.data.onOpen) body.data.onOpen(item, request);
              else navigate(navigation, href);
            },
            seeAll: seeAll(body.data.seeAll, "space"),
          },
        };
      }
      case "results":
        return {
          ...body,
          data: {
            ...body.data,
            spaceId,
            results: body.data.results.flatMap((result) => {
              if (result.space.id !== spaceId) return [];
              const href =
                destination(result.href, "task", { key: result.taskKey }) ??
                destination(result.href, "file") ??
                allowedRouteHref(base, navigation, result.href, "file_link", {
                  spaceId,
                });
              return href ? [{ ...result, href }] : [];
            }),
            historicalArrivals: body.data.historicalArrivals?.filter(
              (arrival) => arrival.spaceId === spaceId,
            ),
            seeAll: seeAll(body.data.seeAll, "files"),
          },
        };
      case "pinned":
        return isReleased("pins", released)
          ? {
              ...body,
              data: {
                ...body.data,
                context: { page: "space", spaceId, view: "overview" },
                pins: body.data.pins.flatMap((pin): PinnedProps["pins"] => {
                  if (pin.space && pin.space.id !== spaceId) return [];
                  if (pin.access !== "open") return [pin];
                  const routes = {
                    goal: ["goal"],
                    entry: ["knowledge"],
                    "live-view": ["task_live", "goal_live"],
                    file: ["file"],
                    link: ["file"],
                  } as const;
                  const href =
                    pin.kind === "link"
                      ? (allowedSourceHref(base, navigation, pin.href, "file", {
                          spaceId,
                          params,
                        }) ??
                        allowedRouteHref(
                          base,
                          navigation,
                          pin.href,
                          "file_link",
                          { spaceId },
                        ))
                      : (destination(pin.href, routes[pin.kind]) ??
                        (pin.kind === "file"
                          ? allowedRouteHref(
                              base,
                              navigation,
                              pin.href,
                              "file_link",
                              { spaceId },
                            )
                          : undefined));
                  if (!href)
                    return [
                      {
                        id: pin.id,
                        title: pin.title,
                        space: pin.space,
                        kind: pin.kind,
                        access: "unavailable",
                      },
                    ];
                  if (pin.kind !== "file" || !pin.version?.newer)
                    return [{ ...pin, href }];
                  const { newer } = pin.version;
                  const newerHref =
                    destination(newer.href, "file") ??
                    allowedRouteHref(
                      base,
                      navigation,
                      newer.href,
                      "file_link",
                      { spaceId },
                    );
                  return [
                    {
                      ...pin,
                      href,
                      version: {
                        ...pin.version,
                        newer: newerHref
                          ? { label: newer.label, href: newerHref }
                          : undefined,
                      },
                    },
                  ];
                }),
                onUnpin: lead && canWrite ? body.data.onUnpin : undefined,
                seeAll: seeAll(body.data.seeAll, "space"),
              },
            }
          : undefined;
      case "deadlines":
        return {
          ...body,
          records: body.records.filter((record) => record.spaceId === spaceId),
          rows: scopedRows(body.rows),
        };
      case "rows":
        if (
          (kind === "feed" && !isReleased("feed", released)) ||
          (kind === "changes" && !isReleased("seen_state", released))
        )
          return;
        return {
          ...body,
          rows: scopedRows(body.rows),
          seeAll: seeAll(body.seeAll, "space_feed"),
        };
      case "since":
        return isReleased("seen_state", released)
          ? {
              ...body,
              data: {
                ...body.data,
                changes: body.data.changes.filter(({ id }) => id === spaceId),
                seeAll: seeAll(body.data.seeAll, "space_feed"),
              },
            }
          : undefined;
      case "spend":
        return isReleased("figures", released)
          ? {
              ...body,
              data: {
                ...body.data,
                records: body.data.records.filter(
                  (row) => row.spaceId === spaceId,
                ),
                seeAll: seeAll(body.data.seeAll, "goals"),
              },
            }
          : undefined;
      case "knowledge":
        return isReleased("space_pages", released) ? body : undefined;
      case "knowledgeHealth":
        if (!isReleased("space_pages", released)) return;
        if (body.data.space.id !== spaceId) return;
        return {
          ...body,
          data: {
            ...body.data,
            entries: body.data.entries?.map((entry) => ({
              ...entry,
              href: entry.href
                ? destination(entry.href, "knowledge")
                : undefined,
            })),
            seeAll: seeAll(body.data.seeAll, "knowledge"),
          },
        };
    }
  }
}

function resultsState(
  data: Extract<OverviewBody, { type: "results" }>["data"],
  size: WidgetFrameProps["size"],
) {
  const state = data.state;
  return size === "L" &&
    data.historicalArrivals?.length &&
    state?.kind === "empty" &&
    state.illustration === null &&
    state.message === undefined &&
    state.content === undefined
    ? undefined
    : state;
}

function PersonFace({ name }: { name: string }) {
  return (
    <span className={css.actor} aria-hidden="true">
      <Avatar size="sm">
        <AvatarFallback>{personInitials(name, 1)}</AvatarFallback>
      </Avatar>
    </span>
  );
}
function Identity({ actor, name }: { actor?: ChapterActor; name: string }) {
  return actor?.kind === "agent" ? (
    <AgentMark {...actor.agent} nested />
  ) : (
    <span className={css.actor}>
      <PersonFace name={name} />
      {name}
    </span>
  );
}
function SummaryRows({ rows }: { rows: readonly SummaryRow[] }) {
  return (
    <Rows
      rows={rows.map(({ id, title, note, open, actor, credit, status }) => ({
        id,
        note,
        open,
        title: actor ? <Identity actor={actor} name={title} /> : title,
        icon: credit ? (
          <Identity
            actor={credit}
            name={
              credit.kind === "agent" ? credit.agent.name : credit.person.name
            }
          />
        ) : undefined,
        mark: status ? (
          <StateChip tone={status.tone}>{status.label}</StateChip>
        ) : undefined,
      }))}
    />
  );
}
const rowLimits = { S: 3, M: 3, L: 3, phone: 3 };

function WaitingOnPeople({ data }: { data: Waiting }) {
  const t = useTranslations();
  const format = useFormats();
  const { waitCount, ownCount, reader, readerId, others } = data;
  const isReader = ({ who, whoId }: Waiting["others"][number]) =>
    readerId === undefined && whoId === undefined
      ? who === reader
      : readerId !== undefined && whoId === readerId;
  const people = new Map<
    string,
    { who: string; count: number; blocking: number }
  >();
  let ownBlocking = 0;
  for (const other of others) {
    const blocks = other.request?.blocking ? 1 : 0;
    if (isReader(other)) {
      ownBlocking += blocks;
      continue;
    }
    const key = other.whoId ?? other.who;
    const current = people.get(key);
    people.set(key, {
      who: other.who,
      count: (current?.count ?? 0) + 1,
      blocking: (current?.blocking ?? 0) + blocks,
    });
  }
  const peopleRows = [
    ...(ownCount > 0
      ? [
          {
            key: "you",
            name: reader,
            count: ownCount,
            blocking: ownBlocking,
            self: true,
          },
        ]
      : []),
    ...Array.from(people)
      .sort(([, a], [, b]) => format.compare(a.who, b.who))
      .map(([key, { who, count, blocking }]) => ({
        key,
        name: who,
        count,
        blocking,
        self: false,
      })),
  ].slice(0, 4);
  return waitCount ? (
    <div className={css.waitingFigure}>
      <p className={css.waitingTotal}>
        <strong
          aria-label={t("web.spaceOverview.overview.waitingCount", {
            number: waitCount,
            count: format.number(waitCount),
          })}
        >
          {format.number(waitCount)}
        </strong>
        {data.blockingCount > 0 && (
          <span>
            {t("web.spaceOverview.overview.holdsUpCount", {
              count: data.blockingCount,
            })}
          </span>
        )}
      </p>
      <ul>
        {peopleRows.map(({ key, name, count, blocking, self }) => (
          <li key={key}>
            <PersonFace name={name} />
            <span dir="auto">
              {self ? t("web.spaceOverview.client.you") : name}
            </span>
            <strong>
              {blocking > 0
                ? t("web.spaceOverview.overview.waitingPersonBlocking", {
                    count: format.number(count),
                    blocking,
                  })
                : format.number(count)}
            </strong>
          </li>
        ))}
      </ul>
    </div>
  ) : (
    <p className={css.actor}>
      <span className={css.actor} aria-hidden="true">
        {[1, 2, 3].map((face) => (
          <Avatar size="sm" variant="hollow" key={face} />
        ))}
      </span>
      {t("web.spaceOverview.overview.nothingWaiting")}
    </p>
  );
}
export function OverviewWidgetBody({
  data,
  phone,
  full = false,
  size = phone ? "phone" : "M",
  navigation,
}: {
  data: OverviewBody;
  phone: boolean;
  full?: boolean;
  size?: WidgetFrameProps["size"];
  navigation: RouteNavigation;
}) {
  const t = useTranslations();
  switch (data.type) {
    case "goals":
      return data.goals.length ? (
        <>
          <HomeGoals
            variant="check-progress"
            featureFirst={!full && !phone}
            detail={full}
            phone={phone}
            day={data.day}
            limit={full ? data.goals.length : rowLimits[size]}
            history={size === "L"}
            spaces={data.spaces}
            goals={[...data.goals].sort((a, b) => {
              const rank: Readonly<Record<string, number>> = {
                off: 0,
                blocked: 1,
                risk: 2,
                missing: 3,
                on: 4,
                unrated: 4,
                noagent: 4,
                proposed: 5,
              };
              const health = (state: string) => rank[state] ?? 4;
              if (data.order === "deadline") {
                if (!a.due && !b.due) return 0;
                return (
                  ((a.due ?? "9999") < (b.due ?? "9999")
                    ? -1
                    : (a.due ?? "9999") > (b.due ?? "9999")
                      ? 1
                      : 0) || health(a.state) - health(b.state)
                );
              }
              return health(a.state) - health(b.state);
            })}
            onOpen={data.onOpen}
          />
          {!full &&
            data.goals.length > rowLimits[size] &&
            (data.listHref ?? data.create) && (
              <Button
                variant="ghost"
                size="page-action"
                trailingIcon={ChevronRight}
                render={<a href={data.listHref ?? data.create} />}
                onClick={(event) => {
                  const target = data.listHref ?? data.create;
                  if (target)
                    followRouteLink(event, target, navigation.onNavigate);
                }}
              >
                {t("web.spaceOverview.overview.seeAllGoalsCount", {
                  count: data.goals.length,
                })}
              </Button>
            )}
        </>
      ) : (
        <div className={css.spread}>
          {t("web.spaceOverview.overview.noGoals")}{" "}
          {(data.create || data.onCreate) && (
            <Button
              variant="ghost"
              size="page-action"
              trailingIcon={ChevronRight}
              render={data.create ? <a href={data.create} /> : undefined}
              onClick={(event) => {
                if (!data.create) data.onCreate?.();
                else if (data.onCreate)
                  followRouteLink(event, data.create, data.onCreate);
                else followRouteLink(event, data.create, navigation.onNavigate);
              }}
            >
              {t("web.spaceOverview.overview.newGoal")}
            </Button>
          )}
        </div>
      );
    case "waiting":
      return <WaitingOnPeople data={data} />;
    case "agents":
      return (
        <AtWorkNow
          {...data.data}
          size={phone ? "phone" : "L"}
          headingLevel={2}
          aria-label={t("web.spaceOverview.overview.atWorkNowDetails")}
        />
      );
    case "returned":
      return (
        <ReturnedAndFailed
          {...data.data}
          full={full}
          size={phone ? "phone" : "L"}
          headingLevel={2}
          aria-label={t("web.spaceOverview.overview.returnedAndFailedDetails")}
        />
      );
    case "live":
      return (
        <LiveNow {...data.data} size={phone ? "phone" : "L"} headingLevel={2} />
      );
    case "results":
      return (
        <LatestResults
          {...data.data}
          size={phone ? "phone" : "L"}
          state={resultsState(data.data, phone ? "phone" : "L")}
          headingLevel={2}
        />
      );
    case "since":
      return (
        <SinceYouLooked
          {...data.data}
          size={phone ? "phone" : "L"}
          headingLevel={2}
        />
      );
    case "pinned":
      return (
        <Pinned
          {...data.data}
          size={phone ? "phone" : "L"}
          headingLevel={2}
          onUnpin={data.data.onUnpin}
          showAll={full}
          role={full ? "group" : undefined}
          seeAll={full ? undefined : data.data.seeAll}
        />
      );
    case "knowledge":
      return data.summary ? (
        <KnowledgeOverviewSummary {...data.summary} />
      ) : (
        <p>{t("web.spaceOverview.overview.noKnowledge")}</p>
      );
    case "knowledgeHealth":
      return (
        <KnowledgeHealth
          {...data.data}
          headingLevel={2}
          onNavigateEntry={(href, event) => {
            followRouteLink(event, href, navigation.onNavigate);
          }}
        />
      );
    case "rows":
      return data.rows.length || data.count !== undefined ? (
        <>
          {data.count !== undefined && (
            <Count
              value={data.count}
              label={t("web.spaceOverview.overview.newChanges")}
            />
          )}
          <SummaryRows
            rows={data.rows.slice(0, full ? undefined : data.limit)}
          />
        </>
      ) : (
        <p>{data.empty}</p>
      );
    case "deadlines":
      return data.records.length ? (
        <SummaryRows rows={data.rows} />
      ) : (
        <p>{t("web.spaceOverview.overview.noDeadlines")}</p>
      );
    case "spend":
      return (
        <AgentSpend
          {...data.data}
          size={phone ? "phone" : "M"}
          full={full}
          seeAll={full ? undefined : data.data.seeAll}
          showLastReported
          headingLevel={2}
          onNavigateAgent={(href, event) => {
            followRouteLink(event, href, navigation.onNavigate);
          }}
        />
      );
  }
}
export function OverviewWidgetFrame({
  widget,
  frame,
  phone,
  preview = false,
  navigation,
}: {
  widget: OverviewWidget;
  frame: Pick<
    WidgetFrameProps,
    "size" | "headingLevel" | "plainHeading" | "optionsTarget"
  >;
  phone: boolean;
  preview?: boolean;
  navigation: RouteNavigation;
}) {
  const t = useTranslations();
  const [goalOrder, setGoalOrder] = useState<"health" | "deadline">("health");
  const original = widget.content;
  const data =
    original.type === "goals"
      ? { ...original, order: original.order ?? goalOrder }
      : original;
  const order =
    data.type === "goals"
      ? {
          value: data.order,
          options: [
            {
              value: "health",
              label: t("web.spaceOverview.overview.sortWorstHealth"),
            },
            {
              value: "deadline",
              label: t("web.spaceOverview.overview.sortNearestDeadline"),
            },
          ],
          onChange: (value: string) => {
            if (value !== "health" && value !== "deadline") return;
            setGoalOrder(value);
            data.onOrderChange?.(value);
          },
        }
      : undefined;

  const destination: SeeAllTarget | undefined =
    data.type === "goals"
      ? data.listHref
        ? { href: data.listHref }
        : undefined
      : data.type === "rows"
        ? data.seeAll
        : "data" in data && "seeAll" in data.data
          ? data.data.seeAll
          : undefined;
  const destinationHref = destination?.href;
  const destinationOpen =
    destination?.onClick ??
    (destinationHref
      ? () => {
          navigate(navigation, destinationHref);
        }
      : undefined);
  const opensPage = ["goals", "results", "since", "rows", "agents"].includes(
    data.type,
  );
  const open = opensPage
    ? (destinationOpen ?? widget.open)
    : (widget.open ?? destinationOpen);
  const title = preview || widget.loading || widget.retry ? undefined : open;
  const pending = preview
    ? undefined
    : widget.retry
      ? { kind: "failed" as const, onRetry: widget.retry }
      : widget.loading
        ? { kind: "loading" as const }
        : undefined;
  if (preview && (widget.loading || widget.retry))
    return (
      <WidgetFrame {...frame} title={widget.title} icon={widget.icon}>
        <Skeleton shape="sheet" className={css.previewSheet} />
      </WidgetFrame>
    );
  if (data.type === "live")
    return (
      <LiveNow
        {...frame}
        {...data.data}
        onTitleOpen={title}
        state={pending}
        menu={preview ? { disabled: true } : undefined}
        onOpen={preview ? undefined : data.data.onOpen}
        seeAll={preview ? undefined : data.data.seeAll}
      />
    );
  if (data.type === "results")
    return (
      <LatestResults
        {...frame}
        {...data.data}
        onTitleOpen={title}
        state={pending ?? resultsState(data.data, frame.size)}
        limit={2}
        menu={preview ? { disabled: true } : undefined}
        seeAll={preview ? undefined : data.data.seeAll}
      />
    );
  if (data.type === "pinned")
    return (
      <Pinned
        {...frame}
        {...data.data}
        onTitleOpen={title}
        state={pending}
        seeAll={preview ? undefined : data.data.seeAll}
        onUnpin={preview ? undefined : data.data.onUnpin}
      />
    );
  if (data.type === "agents")
    return (
      <AtWorkNow
        {...frame}
        {...data.data}
        headerNotice={preview ? undefined : widget.headerNotice}
        onTitleOpen={title}
        state={pending}
        onOpen={preview ? undefined : data.data.onOpen}
        menu={preview ? { disabled: true } : undefined}
        seeAll={preview ? undefined : data.data.seeAll}
      />
    );
  if (data.type === "returned")
    return (
      <ReturnedAndFailed
        {...frame}
        {...data.data}
        onTitleOpen={title}
        state={pending}
        menu={preview ? { disabled: true } : undefined}
        seeAll={preview ? undefined : data.data.seeAll}
      />
    );
  if (data.type === "spend")
    return (
      <AgentSpend
        {...frame}
        {...data.data}
        records={
          preview
            ? data.data.records.map((record) => ({
                ...record,
                agentHref: undefined,
              }))
            : data.data.records
        }
        state={pending}
        onTitleOpen={title}
        showLastReported
        menu={preview ? { disabled: true } : undefined}
        seeAll={preview ? undefined : data.data.seeAll}
        onNavigateAgent={
          preview
            ? undefined
            : (href, event) => {
                followRouteLink(event, href, navigation.onNavigate);
              }
        }
      />
    );
  // The timeline keeps its date axis behind a loading or failed state, so the plain frame draws those.
  if (!preview && !pending && data.type === "deadlines")
    return (
      <Deadlines
        {...frame}
        today={data.today}
        viewer={data.viewer}
        viewerId={data.viewerId}
        records={data.records}
        onTitleOpen={title}
        seeAll={title && { onClick: title }}
      />
    );
  if (data.type === "since")
    return (
      <SinceYouLooked
        {...frame}
        {...data.data}
        onTitleOpen={title}
        state={pending}
        menu={preview ? { disabled: true } : undefined}
        seeAll={preview ? undefined : data.data.seeAll}
      />
    );
  if (data.type === "knowledgeHealth") {
    const healthHref = data.data.seeAll?.href;
    const healthTitleOpen =
      preview || widget.loading || Boolean(widget.retry) || widget.empty
        ? undefined
        : (title ??
          (data.data.seeAll?.onClick
            ? data.data.seeAll.onClick
            : healthHref
              ? () => {
                  if (navigation.onNavigate) navigation.onNavigate(healthHref);
                  else window.location.assign(healthHref);
                }
              : undefined));
    return (
      <KnowledgeHealth
        headingLevel={frame.headingLevel}
        {...data.data}
        entries={
          preview
            ? data.data.entries?.map((entry) => ({
                ...entry,
                href: undefined,
              }))
            : data.data.entries
        }
        onTitleOpen={healthTitleOpen}
        state={pending}
        seeAll={preview ? undefined : data.data.seeAll}
        onNavigateEntry={
          preview
            ? undefined
            : (href, event) => {
                followRouteLink(event, href, navigation.onNavigate);
              }
        }
      />
    );
  }
  const body = (
    <OverviewWidgetBody
      data={data}
      phone={phone}
      size={frame.size}
      navigation={navigation}
    />
  );
  return (
    <WidgetFrame
      {...frame}
      title={widget.title}
      icon={widget.icon}
      onTitleOpen={title}
      state={
        pending?.kind === "loading"
          ? { ...pending, shape: "rows" }
          : (pending ??
            (widget.empty ? { kind: "empty", content: body } : undefined))
      }
      menu={preview || !order ? undefined : { order }}
      seeAll={
        !preview && data.type === "rows" && data.rows.length && data.seeAll
          ? {
              ...data.seeAll,
              label: t("web.spaceOverview.overview.seeAllInFeed"),
            }
          : undefined
      }
    >
      {widget.empty || widget.loading ? undefined : body}
    </WidgetFrame>
  );
}
