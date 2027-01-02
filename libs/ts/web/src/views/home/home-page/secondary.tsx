import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import type { Activity } from "../../catch-up/notifications/inbox/activity";
import { routePath, type RouteId } from "../../../routes";
import type { Request } from "../../spaces/requests/request";
import { AgentMark } from "@lorebay/ui/agent-mark";
import {
  HomeAgentSpend,
  spendHomeRows,
  type AgentSpendProps,
  type HomeSpendReading,
} from "@lorebay/ui/agent-spend";
import { HomeAskedByYou } from "@lorebay/ui/asked-by-you";
import { Button } from "@lorebay/ui/button";
import type { CantOpenProps } from "@lorebay/ui/cant-open";
import type { ConnectedToolsProps } from "@lorebay/ui/connected-tools";
import {
  signInAgents,
  toolStateLabel,
  toolStates,
  type HomeTool,
} from "./widget-order";
import {
  HomeDoneLately,
  doneLatelyTotals,
  doneLatelyWeek,
  type DoneLatelyProps,
  type HomeOutcome,
} from "@lorebay/ui/done-lately";
import { Figure } from "@lorebay/ui/figure";
import { HomeGetStarted } from "@lorebay/ui/get-started";
import { Icon } from "@lorebay/ui/icon";
import type { KnowledgeToReviewProps } from "@lorebay/ui/knowledge-to-review";
import { HomeLatestResults, type ResultCard } from "@lorebay/ui/latest-results";
import {
  HomeLiveNow,
  liveHomeRows,
  type LiveReading,
} from "@lorebay/ui/live-now";
import type { PinnedProps, PinnedRecord } from "@lorebay/ui/pinned";
import { StatFigure } from "@lorebay/ui/stat-figure";
import {
  HomeStorage,
  shownStorage,
  type StorageProps,
} from "@lorebay/ui/storage";
import { HomeThisWeek } from "@lorebay/ui/this-week";
import {
  Count,
  Empty,
  Person,
  Rows,
  WidgetBody,
  day,
  inScope,
  minute,
  sizeLimit,
  widgetTint,
  type HomeGoal,
  type WidgetContentProps,
} from "@lorebay/ui/widget-content";
import { useFormats } from "@lorebay/ui/format";
import { BookOpen, Link2Off, Radio, Target } from "lucide-react";
import type { ComponentProps, ReactNode } from "react";
import { agentEntry, healthWords, linkedRequests, requestHref } from "./model";
import { PinUndoScope, usePinUndoFeedback } from "../../../shell/pin-undo";
import { requestKindText } from "./widgets";

function activityKindLabel(
  t: Translate,
  kind: NonNullable<Activity["kind"]>,
): string {
  switch (kind) {
    case "Question":
    case "Approval":
    case "Review":
    case "Goal decision":
      return requestKindText(t, kind);
    case "Result":
      return t("web.home.secondary.activityResult");
    case "Task":
      return t("web.home.secondary.activityTask");
    case "Goal":
      return t("web.home.secondary.activityGoal");
    case "Space":
      return t("web.home.secondary.activitySpace");
    case "Org":
      return t("web.home.secondary.activityOrg");
    case "Knowledge":
      return t("web.home.secondary.activityKnowledge");
    case "Comment":
      return t("web.home.secondary.activityComment");
    case "Reply":
      return t("web.home.secondary.activityReply");
    case "Security":
      return t("web.home.secondary.activitySecurity");
  }
}

export type { ResultCard } from "@lorebay/ui/latest-results";
type SecondaryKind =
  | "week"
  | "results"
  | "asked"
  | "live"
  | "spend"
  | "done"
  | "feed"
  | "knowledge"
  | "pinned"
  | "start"
  | "tools"
  | "cant-open"
  | "storage";

type Props = Omit<WidgetContentProps, "waiting"> & {
  kind: SecondaryKind;
  data: HomeSecondaryData;
  waiting?: readonly Request[];
  routeToSpace: (
    id: string | undefined,
    route: RouteId,
    params?: Record<string, string>,
    search?: string,
  ) => string | undefined;
  agentsHref?: string;
  namespaceHref?: string;
  setupCardLine?: ReactNode;
};
type BodyProps = Omit<Props, "kind">;
type AcceptedResult = Activity & {
  object: string;
  actor: string;
  href: string;
};

/** `byId` and `byHarness` are the acting agent's; `by` is only its name. */
export type HomeFeedRow = Activity & {
  byId?: string;
  byBareName?: string;
  byHarness?: string;
};

function HomeAgentMark({
  agent,
  contributors,
}: {
  agent: {
    id?: string;
    name: string;
    bareName?: string;
    harness?: string;
    tone?: ComponentProps<typeof AgentMark>["tone"];
  };
  contributors: WidgetContentProps["contributors"];
}) {
  const tint = agentEntry(contributors, agent.id)?.tint;
  return (
    <AgentMark
      name={agent.name}
      bareName={agent.bareName}
      tone={agent.tone ?? (tint && widgetTint[tint])}
      harness={agent.harness}
      nested
    />
  );
}

export type HomeSecondaryData = {
  today: string;
  asOf: number;
  allGoals: readonly HomeGoal[];
  galleryRequests: readonly Request[];
  latestResults: readonly ResultCard[];
  reviewedResultId?: string;
  askedByYou: readonly { person: string; request: Request }[];
  feed: readonly HomeFeedRow[];
  live: readonly LiveReading[];
  spend: readonly HomeSpendReading[];
  spendDays?: AgentSpendProps["days"];
  spendBudgets?: AgentSpendProps["budgets"];
  done: Pick<DoneLatelyProps, "today" | "weeks" | "goals">;
  accepted: readonly (AcceptedResult & { readerOwnsGoal?: boolean })[];
  decidedResult?: AcceptedResult;
  knowledge: Pick<KnowledgeToReviewProps, "reader"> & {
    batches: readonly (KnowledgeToReviewProps["batches"][number] & {
      flag?: string;
      requestId?: string;
      href?: string;
    })[];
  };
  pinned: Pick<PinnedProps, "pins" | "onUnpin">;
  tools: readonly HomeTool[];
  inaccessible: CantOpenProps["links"];
  storage?: Pick<StorageProps, "usage" | "breakdowns"> & {
    goalBreakdowns?: StorageProps["breakdowns"];
  };
};

function askedRows({
  data,
  scope,
  filters,
}: Pick<Props, "data" | "scope" | "filters">) {
  return data.askedByYou.filter(
    ({ request }) =>
      inScope(scope, request.target.spaceId) &&
      (!filters?.agent || request.asker === filters.agent),
  );
}

function Asked({
  size,
  phone,
  preview,
  scope,
  fullList,
  onOpen,
  data,
  contributors,
  order,
  filters,
}: BodyProps) {
  const format = useFormats();
  const records = askedRows({ data, scope, filters }).sort(
    (a, b) =>
      (order === "person" ? format.compare(a.person, b.person) : 0) ||
      (order === "space"
        ? format.compare(a.request.target.spaceId, b.request.target.spaceId)
        : 0) ||
      b.request.minutes - a.request.minutes,
  );
  return (
    <HomeAskedByYou
      size={size}
      phone={phone}
      preview={preview}
      fullList={fullList}
      contributors={contributors}
      records={records.map(({ person, request }) => ({
        id: request.id,
        title: request.question,
        recipient: person,
        kind: request.kind,
        age: request.age,
        ageMinutes: request.minutes,
        detail: request.target.title,
        href: requestHref(request),
      }))}
      onOpen={onOpen}
    />
  );
}

function acceptedThisWeek(
  data: HomeSecondaryData,
  scope?: readonly string[],
  followAlong?: boolean,
) {
  const week = doneLatelyWeek(data.today).start * day;
  return data.accepted.filter(
    (record) =>
      data.asOf - record.minutes * minute >= week &&
      (followAlong || record.readerOwnsGoal) &&
      inScope(scope, record.space),
  );
}

export function secondaryHidden(
  data: HomeSecondaryData,
  scope?: readonly string[],
  followAlong?: boolean,
  verdict?: Props["resultReview"],
  kind?: string,
) {
  const counts = doneLatelyTotals({
    today: data.today,
    weeks: data.done.weeks,
    scopeIds: scope,
  });
  return (
    (kind === "result" || !counts.goalsAchieved) &&
    (kind === "goal" ||
      (!counts.resultsAccepted &&
        !acceptedThisWeek(data, scope, followAlong).length &&
        !(verdict === "accepted" && inScope(scope, data.decidedResult?.space))))
  );
}

function Done({
  preview,
  phone,
  size,
  scope,
  followAlong,
  fullList,
  resultReview,
  onOpen,
  data,
  spaces,
  contributors,
  order,
  filters,
}: BodyProps) {
  const format = useFormats();
  const today = preview ? data.done.today : data.today;
  const accepted = preview ? [] : acceptedThisWeek(data, scope, followAlong);
  const decided =
    resultReview === "accepted" &&
    !preview &&
    data.decidedResult &&
    inScope(scope, data.decidedResult.space)
      ? [data.decidedResult]
      : [];
  const recent = [...decided, ...accepted];
  const weekOf = new Date(doneLatelyWeek(today).start * day)
    .toISOString()
    .slice(0, 10);
  const input = {
    today,
    weeks: [
      ...data.done.weeks,
      ...recent.map((item) => ({
        spaceId: item.space ?? "",
        weekOf,
        goalsAchieved: 0,
        resultsAccepted: 1,
      })),
    ],
    scopeIds: scope,
  };
  if (
    !preview &&
    secondaryHidden(data, scope, followAlong, resultReview, filters?.kind)
  )
    return null;
  const kind =
    filters?.kind === "result" || filters?.kind === "goal"
      ? filters.kind
      : undefined;
  const events: (HomeOutcome & { spaceId: string; time: number })[] = [
    ...recent.map((item) => ({
      kind: "result" as const,
      id: item.id,
      title: item.object,
      spaceId: item.space ?? "",
      time: data.asOf - item.minutes * minute,
      actor: item.actor,
      detail: item.note,
      href: item.href,
    })),
    ...data.done.goals
      .filter(
        (goal) => inScope(scope, goal.space.id) && goal.achievedOn >= weekOf,
      )
      .map((goal) => ({
        kind: "goal" as const,
        id: goal.id,
        title: goal.title,
        spaceId: goal.space.id,
        time: Date.parse(goal.achievedOn),
        spaceName: goal.space.name,
      })),
  ];
  const spaceName = (id: string) =>
    spaces.find((space) => space.id === id)?.name ?? id;
  const records = events.sort(
    (a, b) =>
      (order === "space"
        ? format.compare(spaceName(a.spaceId), spaceName(b.spaceId))
        : 0) || b.time - a.time,
  );
  return (
    <HomeDoneLately
      input={input}
      records={records}
      kind={kind}
      size={size}
      phone={phone}
      preview={preview}
      fullList={fullList}
      contributors={contributors}
      onOpen={onOpen}
    />
  );
}

function feedRows({
  data,
  scope,
  filters,
}: Pick<Props, "data" | "scope" | "filters">) {
  return data.feed.filter(
    (record) =>
      record.space &&
      inScope(scope, record.space) &&
      (!filters?.kind || record.group === filters.kind) &&
      (!filters?.agent || (record.byId ?? record.by) === filters.agent) &&
      (!filters?.goal || record.request?.target.title === filters.goal),
  );
}

function Feed({
  size,
  phone,
  preview,
  scope,
  fullList,
  onOpen,
  data,
  contributors,
  order,
  filters,
}: BodyProps) {
  const t = useTranslations();
  const records = feedRows({ data, scope, filters })
    .sort(
      (a, b) =>
        (order === "unseen" ? Number(b.unread) - Number(a.unread) : 0) ||
        a.minutes - b.minutes,
    )
    .slice(0, fullList ? undefined : preview ? 2 : phone ? 3 : sizeLimit[size]);
  if (!records.length)
    return (
      <Empty
        name={t("web.home.catalog.widgets.feed.title")}
        message={t("web.home.secondary.feedEmpty")}
      />
    );
  return (
    <Rows
      preview={preview}
      rows={records.map((record) => ({
        id: record.id,
        title: record.object ?? record.title ?? record.text ?? record.note,
        note: record.by ? (
          <HomeAgentMark
            agent={{
              id: record.byId,
              name: record.by,
              bareName: record.byBareName,
              harness: record.byHarness,
            }}
            contributors={contributors}
          />
        ) : record.actor && record.actor !== "Lorebay" ? (
          <Person name={record.actor} contributors={contributors} />
        ) : (
          record.note
        ),
        mark: record.kind && activityKindLabel(t, record.kind),
        open: () => {
          onOpen(
            record.object ?? record.title ?? record.text ?? record.note,
            record.note,
            record.href,
          );
        },
      }))}
    />
  );
}

function knowledgeRows({
  data,
  scope,
  filters,
  waiting,
  preview,
  readOnly,
}: Pick<
  Props,
  "data" | "scope" | "filters" | "waiting" | "preview" | "readOnly"
>) {
  const waitingRequests = preview ? undefined : waiting;
  const currentRequests = new Map(
    (waitingRequests ?? data.galleryRequests).map((request) => [
      request.id,
      request,
    ]),
  );
  return data.knowledge.batches
    .filter(
      (batch) =>
        !readOnly &&
        batch.canReview &&
        inScope(scope, batch.space.id) &&
        (!filters?.reviewer ||
          (filters.reviewer === "yours") ===
            (batch.waitingOn.id === data.knowledge.reader.id)) &&
        (!filters?.flag || batch.flag === filters.flag),
    )
    .flatMap((batch) => {
      if (!batch.requestId) return [batch];
      const request = currentRequests.get(batch.requestId);
      if (!request)
        return waitingRequests &&
          batch.waitingOn.id === data.knowledge.reader.id
          ? []
          : [batch];
      return [
        {
          ...batch,
          changeCount: request.changes?.length ?? batch.changeCount,
          age: request.age,
          ageMinutes: request.minutes,
          href: requestHref(request),
        },
      ];
    });
}

function Knowledge({
  size,
  phone,
  preview,
  scope,
  waiting,
  readOnly,
  offline,
  fullList,
  onOpen,
  data,
  routeToSpace,
  contributors,
  order,
  filters,
}: BodyProps) {
  const t = useTranslations();
  const format = useFormats();
  const records = knowledgeRows({
    data,
    scope,
    filters,
    waiting,
    preview,
    readOnly,
  }).sort(
    (a, b) =>
      Number(b.waitingOn.id === data.knowledge.reader.id) -
        Number(a.waitingOn.id === data.knowledge.reader.id) ||
      (order === "space" ? format.compare(a.space.name, b.space.name) : 0) ||
      (order === "most" ? b.changeCount - a.changeCount : 0) ||
      b.ageMinutes - a.ageMinutes,
  );
  if (!records.length)
    return (
      <Empty
        name={t("web.home.catalog.widgets.knowledge.title")}
        message={t("web.home.secondary.knowledgeEmpty")}
      />
    );
  const total = records.reduce((sum, batch) => sum + batch.changeCount, 0);
  const oldest = Math.max(...records.map(({ ageMinutes }) => ageMinutes));
  return (
    <>
      <StatFigure
        name={t("web.home.secondary.knowledgeStatName")}
        value={format.number(total)}
        label={t("web.home.secondary.knowledgeOldest", {
          age: format.age(oldest),
        })}
      />
      {(phone || preview || size !== "S") && (
        <Rows
          preview={preview}
          rows={records
            .slice(
              0,
              fullList ? undefined : phone || preview ? 1 : sizeLimit[size],
            )
            .map((batch) => {
              const title = batch.entryTitles.join(" · ");
              const mark = t("web.home.secondary.knowledgeMark", {
                space: `\u2068${batch.space.name}\u2069`,
                count: batch.changeCount,
                age: batch.age,
              });
              return {
                id: batch.id,
                title,
                note:
                  batch.proposer.kind === "agent" ? (
                    <HomeAgentMark
                      agent={batch.proposer}
                      contributors={contributors}
                    />
                  ) : (
                    <Person
                      name={batch.proposer.name}
                      contributors={contributors}
                    />
                  ),
                mark,
                open: offline
                  ? undefined
                  : () => {
                      onOpen(
                        title,
                        mark,
                        batch.href ??
                          routeToSpace(
                            batch.space.id,
                            "knowledge",
                            undefined,
                            "?view=review",
                          ),
                      );
                    },
              };
            })}
        />
      )}
    </>
  );
}

function homePinRecords(
  pins: readonly PinnedRecord[],
  scope: readonly string[] | undefined,
  visibleSpaces: BodyProps["visibleSpaces"],
  order: BodyProps["order"],
  filters: BodyProps["filters"],
  compare: (a: string, b: string) => number,
) {
  return pins
    .filter(
      (pin) =>
        pin.kind !== "file" &&
        pin.kind !== "link" &&
        (!filters?.kind || pin.kind === filters.kind) &&
        inScope(scope, pin.space?.id) &&
        (pin.access === "unavailable" || inScope(visibleSpaces, pin.space?.id)),
    )
    .sort(
      (a, b) =>
        Number(a.access === "unavailable") -
          Number(b.access === "unavailable") ||
        (order === "name" ? compare(a.title, b.title) : 0),
    );
}

function Pinned({
  size,
  phone,
  preview,
  scope,
  visibleSpaces,
  fullList,
  onOpen,
  data,
  order,
  filters,
  offline,
}: BodyProps) {
  const t = useTranslations();
  const words = healthWords(t);
  const format = useFormats();
  const feedback = usePinUndoFeedback();
  const removePin = data.pinned.onUnpin;
  const records = homePinRecords(
    data.pinned.pins,
    scope,
    visibleSpaces,
    order,
    filters,
    format.compare,
  ).slice(0, fullList ? undefined : preview ? 2 : phone ? 3 : sizeLimit[size]);
  if (!records.length)
    return (
      <Empty
        name={t("web.home.catalog.widgets.pinned.title")}
        message={t("web.home.secondary.pinnedEmpty")}
      />
    );
  return (
    <Rows
      tiles={!phone && !preview}
      preview={preview}
      rows={records.map((pin) =>
        pin.access === "unavailable"
          ? {
              id: pin.id,
              title: pin.title,
              note: t("web.home.secondary.cantOpenNote"),
              icon: <Icon icon={Link2Off} />,
              mark: !preview && !offline && removePin && feedback && (
                <Button
                  type="button"
                  size="sm"
                  aria-label={t("web.home.secondary.unpinLabel", {
                    title: `\u2068${pin.title}\u2069`,
                  })}
                  ref={(button) => {
                    feedback.focusHomePin(pin.id, button);
                  }}
                  onClick={(event) => {
                    feedback.removeHomePin(
                      pin,
                      removePin,
                      event.currentTarget,
                      event.detail === 0,
                    );
                  }}
                >
                  {t("web.home.secondary.unpin")}
                </Button>
              ),
            }
          : {
              id: pin.id,
              title: (
                <span
                  ref={(title) => {
                    feedback?.focusHomePin(pin.id, title);
                  }}
                >
                  {pin.title}
                </span>
              ),
              note:
                pin.kind === "goal"
                  ? t.rich("web.home.secondary.pinnedGoalNote", {
                      space:
                        pin.space?.name ?? t("web.home.secondary.goalFallback"),
                      state: words[pin.state] ?? pin.state,
                      spaceMark: (chunks) => <bdi>{chunks}</bdi>,
                    })
                  : pin.kind === "live-view"
                    ? pin.summary
                    : pin.space?.name,
              icon: (
                <Icon
                  icon={
                    pin.kind === "goal"
                      ? Target
                      : pin.kind === "entry"
                        ? BookOpen
                        : Radio
                  }
                />
              ),
              open: () => {
                onOpen(pin.title, pin.space?.name, pin.href);
              },
            },
      )}
    />
  );
}

function GetStarted({
  preview,
  readOnly,
  offline,
  onOpen,
  agentsHref,
  namespaceHref,
  setupCardLine,
}: BodyProps) {
  const t = useTranslations();
  return (
    <HomeGetStarted
      preview={preview}
      hidden={readOnly || offline}
      onConnect={() => {
        onOpen(
          t("web.home.secondary.connectTitle"),
          t("web.home.secondary.connectDetail"),
          agentsHref,
        );
      }}
      onSetGoal={() => {
        onOpen(
          t("web.home.secondary.setGoalTitle"),
          t("web.home.secondary.setGoalDetail"),
          namespaceHref,
        );
      }}
      setupCardLine={setupCardLine}
    />
  );
}

/** A sign-in nobody has used yet has no dates to show. */
function usedWords(
  t: Translate,
  { firstUsed, lastUsed }: ConnectedToolsProps["records"][number],
) {
  if (firstUsed && lastUsed)
    return t("web.home.secondary.usedBoth", {
      first: firstUsed,
      last: lastUsed,
    });
  if (firstUsed) return t("web.home.secondary.firstUsed", { date: firstUsed });
  if (lastUsed) return t("web.home.secondary.lastUsed", { date: lastUsed });
  return "";
}

function toolRows({
  data,
  scope,
  filters,
  readOnly,
}: Pick<Props, "data" | "scope" | "filters" | "readOnly">) {
  return data.tools.filter(
    (record) =>
      !readOnly &&
      (!filters?.state || record.status.state === filters.state) &&
      (!filters?.agent ||
        signInAgents(record).some(({ name }) => name === filters.agent)) &&
      // An agent still waiting for its first space has none to match.
      (record.spaceIds.length
        ? record.spaceIds.some((id) => inScope(scope, id))
        : !scope),
  );
}

function Connected({
  size,
  phone,
  preview,
  scope,
  readOnly,
  offline,
  fullList,
  onOpen,
  data,
  contributors,
  order,
  filters,
}: BodyProps) {
  const t = useTranslations();
  const format = useFormats();
  const records = toolRows({ data, scope, filters, readOnly }).sort((a, b) =>
    order === "tool"
      ? format.compare(a.name, b.name)
      : order === "agent"
        ? format.compare(a.agent.name, b.agent.name)
        : toolStates.indexOf(a.status.state) -
          toolStates.indexOf(b.status.state),
  );
  const needsAttention = records.filter(
    ({ status }) => status.state !== "live",
  );
  if (!needsAttention.length)
    return (
      <Empty
        name={t("web.home.catalog.widgets.tools.title")}
        message={t("web.home.secondary.toolsEmpty")}
      />
    );
  const connected = records.filter(
    ({ status }) => status.state !== "disconnected",
  );
  const agents = new Set(
    connected.flatMap((record) => signInAgents(record).map(({ id }) => id)),
  ).size;
  return (
    <>
      <StatFigure
        name={t("web.home.secondary.toolsStatName")}
        value={format.number(connected.length)}
        label={t("web.home.secondary.toolsStatLabel", {
          tools: connected.length,
          agents,
        })}
      />
      <Rows
        preview={preview}
        rows={(size === "L" || fullList ? records : needsAttention)
          .slice(
            0,
            fullList || size === "L"
              ? undefined
              : phone || preview
                ? 1
                : sizeLimit[size],
          )
          .map((record) => ({
            id: record.id,
            title: record.name,
            note: (
              <>
                {signInAgents(record).map((agent) => (
                  <HomeAgentMark
                    key={agent.id}
                    agent={agent}
                    contributors={contributors}
                  />
                ))}
                {size === "L" && <span>{usedWords(t, record)}</span>}
                {size === "M" && "note" in record && <span>{record.note}</span>}
              </>
            ),
            mark: record.status.label ?? toolStateLabel(t, record.status.state),
            open: offline
              ? undefined
              : () => {
                  onOpen(
                    record.name,
                    [
                      record.machine,
                      "note" in record && record.note,
                      usedWords(t, record),
                    ]
                      .filter(Boolean)
                      .join(" · "),
                    `${agentEntry(contributors, record.agent.id)?.href ?? routePath("agent", { name: record.agent.id })}#${encodeURIComponent(record.id)}`,
                  );
                },
          }))}
      />
    </>
  );
}

function CantOpen({
  size,
  phone,
  preview,
  scope,
  fullList,
  onOpen,
  data,
  routeToSpace,
  contributors,
  order,
}: BodyProps) {
  const t = useTranslations();
  const format = useFormats();
  const records = data.inaccessible
    .filter((record) => inScope(scope, record.spaceId))
    .sort(
      (a, b) =>
        (order === "source"
          ? format.compare(a.source, b.source)
          : order === "goal"
            ? format.compare(
                a.backingCheck?.goalId ?? "",
                b.backingCheck?.goalId ?? "",
              )
            : Number(Boolean(b.backingCheck)) -
              Number(Boolean(a.backingCheck))) ||
        format.compare(b.date, a.date),
    );
  if (!records.length)
    return (
      <Empty
        name={t("web.home.catalog.widgets.cantOpen.title")}
        message={t("web.home.secondary.cantOpenEmpty")}
      />
    );
  return (
    <>
      <Figure name={t("web.home.secondary.cantOpenStatName")}>
        <Count
          value={format.number(records.length)}
          label={t("web.home.secondary.cantOpenCount", {
            count: records.length,
          })}
        />
      </Figure>
      <Rows
        preview={preview}
        rows={records
          .slice(
            0,
            fullList ? undefined : phone || preview ? 1 : sizeLimit[size],
          )
          .map((record) => {
            const reporter =
              record.access === "reported" ? record.reporter : undefined;
            const contact =
              record.access === "reported" ? record.contact : undefined;
            return {
              id: record.id,
              title: record.name,
              note: reporter
                ? contact
                  ? t.rich("web.home.secondary.cantOpenReportedAsk", {
                      reporter: reporter.name,
                      contact: contact.name,
                      reporterMark: () => (
                        <Person
                          name={reporter.name}
                          contributors={contributors}
                        />
                      ),
                      contactMark: () => (
                        <Person
                          name={contact.name}
                          contributors={contributors}
                        />
                      ),
                      ask: (chunks) => <span>{chunks}</span>,
                    })
                  : t.rich("web.home.secondary.cantOpenReported", {
                      reporter: reporter.name,
                      reporterMark: () => (
                        <Person
                          name={reporter.name}
                          contributors={contributors}
                        />
                      ),
                    })
                : t("web.home.secondary.accessUnknown"),
              mark: (
                <time dateTime={record.date}>
                  {format.monthDay(record.date)}
                </time>
              ),
              icon: <Icon icon={Link2Off} />,
              open: () => {
                onOpen(
                  record.name,
                  contact
                    ? t("web.home.secondary.cantOpenDetailAsk", {
                        source: record.source,
                        contact: `\u2068${contact.name}\u2069`,
                      })
                    : record.source,
                  routeToSpace(record.spaceId, "files"),
                );
              },
            };
          })}
      />
    </>
  );
}

function Storage({ size, phone, preview, scope, data, order }: BodyProps) {
  const { usage, breakdowns = [], goalBreakdowns = [] } = data.storage ?? {};
  const [space] = scope ?? [];
  const breakdown =
    space && scope?.length === 1
      ? (order === "goal" ? goalBreakdowns : breakdowns).find(
          ({ spaceIds }) => spaceIds.length === 1 && spaceIds[0] === space,
        )
      : undefined;
  return (
    <HomeStorage
      {...shownStorage(usage, breakdown)}
      size={size}
      phone={phone}
      preview={preview}
    />
  );
}

const bodies = {
  week: (props: BodyProps) => (
    <HomeThisWeek
      {...props}
      waiting={props.waiting && linkedRequests(props.waiting)}
      data={{
        ...props.data,
        galleryRequests: linkedRequests(props.data.galleryRequests),
      }}
    />
  ),
  results: (props: BodyProps) => (
    <HomeLatestResults {...props} waiting={undefined} />
  ),
  asked: Asked,
  live: (props: BodyProps) => (
    <HomeLiveNow
      {...props}
      waiting={props.waiting && linkedRequests(props.waiting)}
      data={{
        ...props.data,
        galleryRequests: linkedRequests(props.data.galleryRequests),
      }}
    />
  ),
  spend: (props: BodyProps) => (
    <HomeAgentSpend {...props} waiting={undefined} />
  ),
  done: Done,
  feed: Feed,
  knowledge: Knowledge,
  pinned: Pinned,
  start: GetStarted,
  tools: Connected,
  "cant-open": CantOpen,
  storage: Storage,
} satisfies Record<SecondaryKind, (props: BodyProps) => ReactNode>;

function secondaryScope({
  kind,
  scope,
  visibleSpaces,
}: Pick<Props, "kind" | "scope" | "visibleSpaces">) {
  const savedScope = scope?.length ? scope : undefined;
  return visibleSpaces && kind !== "pinned"
    ? visibleSpaces.filter((space) => !savedScope || savedScope.includes(space))
    : savedScope;
}

export function emptySecondary(
  input: Pick<
    Props,
    | "kind"
    | "data"
    | "scope"
    | "visibleSpaces"
    | "filters"
    | "waiting"
    | "readOnly"
    | "followAlong"
    | "resultReview"
  >,
) {
  const { kind, data, filters, followAlong, resultReview } = input;
  const scope = secondaryScope(input);
  const query = { ...input, scope };
  switch (kind) {
    case "asked":
      return !askedRows(query).length;
    case "done":
      return secondaryHidden(
        data,
        scope,
        followAlong,
        resultReview,
        filters?.kind,
      );
    case "feed":
      return !feedRows(query).length;
    case "knowledge":
      return !knowledgeRows(query).length;
    case "live":
      return !liveHomeRows(data.live, query).length;
    case "spend":
      return !spendHomeRows(data.spend, query).length;
    case "results":
      return !data.latestResults.some(({ spaceId }) => inScope(scope, spaceId));
    case "tools":
      return !toolRows(query).length;
    case "cant-open":
      return !data.inaccessible.some(({ spaceId }) => inScope(scope, spaceId));
    case "storage":
      return !data.storage?.usage;
    default:
      return false;
  }
}

export function SecondaryContent({ kind, ...props }: Props) {
  const Body = bodies[kind];
  const scope = secondaryScope({ kind, ...props });
  const body = (
    <WidgetBody kind={kind} phone={props.phone} preview={props.preview}>
      <Body {...props} scope={scope} />
    </WidgetBody>
  );
  return kind === "pinned" ? <PinUndoScope>{body}</PinUndoScope> : body;
}
