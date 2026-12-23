"use client";

import { useTranslations } from "#translator";
import { ageHistogramLabels, countWaitAges } from "@lorebay/ui/age-histogram";
import { isolateValues, LtrValue } from "@lorebay/ui/ltr-value";
import { FilterBar, type FilterSelections } from "@lorebay/ui/filter-bar";
import { KindMark, type KindActor } from "@lorebay/ui/kind-mark";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "@lorebay/ui/segmented-control";
import { SidePanel } from "@lorebay/ui/side-panel";
import { QueueRow } from "@lorebay/ui/queue-row";
import { PhonePane } from "@lorebay/ui/request-pane";
import { StackedBar } from "@lorebay/ui/stacked-bar";
import { VerbCounts } from "@lorebay/ui/verb-counts";
import { useContext, useState, type ReactNode } from "react";
import { isReleased } from "../../../../capabilities";
import { routePath } from "../../../../routes";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  allowedRouteHref,
  followRouteLink,
  isPlainLinkClick,
  routeIsVisible,
  type RouteNavigation,
} from "../../../../shell/route-navigation";
import { NoListMatches, PageListState } from "../../../../shell/state-view";
import { needsStepUp, requestHref, type Request } from "../request";
import { requestTargetHref } from "../request-target";
import css from "./waiting-on-people-view.module.css";

export type PeopleMode = "waiting-on-people" | "asked-by-you";
export type PeopleRequest = {
  request: Request;
  person: string;
  goal?: string;
  canDecide?: boolean;
  href?: string;
};

const verbByKind = {
  Question: { key: "answer", heading: "To answer" },
  Approval: { key: "approve", heading: "To approve" },
  Review: { key: "review", heading: "To review" },
  "Goal decision": { key: "decide", heading: "To decide" },
} as const;

export function countPeopleRequestVerbs(requests: readonly Request[]) {
  return Object.entries(verbByKind).flatMap(([kind, { key: verb }]) => {
    const count = requests.filter((request) => request.kind === kind).length;
    return count ? [{ verb, count }] : [];
  });
}

const grouping = ["Kind", "Person", "Goal"] as const;

export function peopleRequestHref(
  base: string,
  navigation: RouteNavigation,
  request: Request,
  projectedHref?: string,
) {
  const { target } = request;
  const { spaceId } = target;
  if (needsStepUp(request)) {
    return isReleased("step_up", navigation.released)
      ? allowedRouteHref(
          base,
          navigation,
          request.stepUpHref,
          ["request_link", "goal_link", "step_up_link"],
          { spaceId },
        )
      : undefined;
  }
  if (!isReleased("focused_view", navigation.released)) return;
  const id = request.targetRequestId ?? request.id;
  const focused = allowedRouteHref(base, navigation, projectedHref, "request", {
    spaceId,
    params: { key: id },
  });
  if (focused) return focused;
  const href = requestTargetHref(base, navigation, {
    ...target,
    href: projectedHref ?? target.href,
  });
  return href && requestHref({ ...request, target: { ...target, href } });
}

export type PeoplePanelProps = {
  mode: PeopleMode;
  phone: boolean;
  close: () => void;
  records: readonly PeopleRequest[];
  spaces: Readonly<Record<string, { name: string; href: string }>>;
  actors: Readonly<Record<string, KindActor>>;
  navigation: RouteNavigation;
  webBase?: string;
  spaceId?: string;
  view?: {
    group: string;
    filters: FilterSelections;
    onGroup: (value: string) => void;
    onFilters: (value: FilterSelections) => void;
  };
};

export function PeoplePanel({
  mode,
  phone,
  close,
  records,
  spaces,
  actors,
  navigation,
  webBase,
  spaceId,
  view,
}: PeoplePanelProps) {
  const t = useTranslations();
  const inheritedBase = useContext(FrameWebBase);
  const base = webBase ?? inheritedBase;
  const isSpace = mode === "waiting-on-people";
  const title = isSpace ? "Waiting on people" : "Asked by you";
  const parent = isSpace ? "space" : "home";
  const readable = (id: string) =>
    navigation.spaces?.some(
      (space) =>
        space.id === id &&
        Boolean(
          allowedRouteHref(base, navigation, space.href, "space", {
            spaceId: id,
          }),
        ),
    );
  const source = records.filter(
    ({ request: { target } }) =>
      (!isSpace || target.spaceId === spaceId) && readable(target.spaceId),
  );
  const [localGroup, setLocalGroup] = useState<string>("Kind");
  const [localFilters, setLocalFilters] = useState<FilterSelections>({});
  const groupBy =
    grouping.find((group) => group === (view?.group ?? localGroup)) ?? "Kind";
  const filters = view?.filters ?? localFilters;
  const setGroupBy = view?.onGroup ?? setLocalGroup;
  const setFilters = view?.onFilters ?? setLocalFilters;
  const fields = [
    isSpace
      ? {
          id: "goal",
          label: "Goal",
          read: (entry: PeopleRequest) => entry.goal ?? "No goal",
        }
      : {
          id: "space",
          label: "Space",
          read: (entry: PeopleRequest) =>
            spaces[entry.request.target.spaceId]?.name ?? "",
        },
    {
      id: "agent",
      label: "Agent",
      read: (entry: PeopleRequest) => entry.request.asker,
    },
    {
      id: "kind",
      label: "Kind",
      read: (entry: PeopleRequest) => entry.request.kind,
    },
  ];
  const filterFields = fields.map(({ id, label, read }) => {
    const counts = new Map<string, number>();
    for (const entry of source) {
      const name = read(entry);
      counts.set(name, (counts.get(name) ?? 0) + 1);
    }
    return {
      id,
      label,
      options: [...counts]
        .sort(([a], [b]) => a.localeCompare(b))
        .map(([value, count]) => ({ value, count })),
    };
  });
  const matching = (selections: FilterSelections) =>
    source.filter((entry) =>
      fields.every(({ id, read }) => {
        const selected = selections[id];
        return !selected?.length || selected.includes(read(entry));
      }),
    );
  const rows = matching(filters).sort(
    (a, b) => b.request.minutes - a.request.minutes,
  );
  const oldest = rows[0]?.request.age;
  const yours: PeopleRequest[] = [];
  const groups = new Map<string, PeopleRequest[]>();
  for (const row of rows) {
    if (isSpace && row.person === "You") {
      yours.push(row);
      continue;
    }
    const group =
      groupBy === "Person"
        ? row.person
        : groupBy === "Goal"
          ? (row.goal ?? "No goal")
          : verbByKind[row.request.kind].heading;
    const members = groups.get(group);
    if (members) members.push(row);
    else groups.set(group, [row]);
  }
  const sections = Array.from(groups, ([name, items]) => ({
    key: `group:${name}`,
    name,
    items,
  }));
  if (groupBy === "Person") {
    sections.sort((a, b) => a.name.localeCompare(b.name));
  }
  if (yours.length)
    sections.unshift({ key: "yours", name: "Yours", items: yours });
  const counts = countPeopleRequestVerbs(rows.map(({ request }) => request));
  const blocking = rows.filter(({ request }) => request.blocking).length;
  if (
    !routeIsVisible(navigation, parent) ||
    (isSpace &&
      (!spaceId ||
        !readable(spaceId) ||
        !isReleased("overview", navigation.released)))
  )
    return null;

  const backHref = isSpace
    ? navigation.spaces?.find(({ id }) => id === spaceId)?.href
    : routePath("home");
  const canGoBack = Boolean(
    allowedRouteHref(base, navigation, backHref, parent, {
      spaceId: isSpace ? spaceId : undefined,
    }),
  );
  const content: ReactNode = (
    <div className={css.people} data-phone={phone || undefined}>
      <h2 className={css.peopleTitle} data-pane-heading tabIndex={-1}>
        {title}
      </h2>
      {source.length > 0 && (
        <>
          <div className={css.peopleSummary} role="status">
            <span className={css.summary}>
              {rows.length} waiting
              {isSpace && ` · ${String(blocking)} blocking`}
              {oldest && ` · ${ageHistogramLabels(t).oldest(oldest)}`}
            </span>
            <VerbCounts phone={phone} counts={counts} />
          </div>
          <div className={css.peopleFilters}>
            <div className={css.groupControl}>
              <span>Group</span>
              <SegmentedControl
                className={css.groupSelect}
                aria-label="Group"
                value={groupBy}
                onValueChange={(value) => {
                  if (typeof value === "string") setGroupBy(value);
                }}
              >
                {grouping.map((value) => (
                  <SegmentedControlItem key={value} value={value}>
                    {value}
                  </SegmentedControlItem>
                ))}
              </SegmentedControl>
            </div>
            <FilterBar
              variant={phone ? "staged" : "inline"}
              className={css.peopleFilterChips}
              fields={filterFields}
              value={filters}
              onValueChange={setFilters}
              getResultCount={(value) => matching(value).length}
            />
          </div>
        </>
      )}
      {rows.length === 0 &&
        (source.length ? (
          <NoListMatches
            message="No requests match these filters."
            onClear={() => {
              setFilters({});
            }}
          />
        ) : (
          <PageListState
            title={
              isSpace ? "No requests waiting" : "Nothing you asked is waiting"
            }
            line={
              isSpace
                ? "Requests agents send to people in this space show up here."
                : "Requests you’ve asked of others show up here."
            }
          />
        ))}
      {sections.map(({ key, name, items }) => {
        const ages = countWaitAges(items.map(({ request }) => request.minutes));
        const parts = Object.entries(ageHistogramLabels(t).buckets).flatMap(
          ([id, { tick, label }]) => {
            const count = ages[id as keyof typeof ages];
            return count
              ? [{ id, tick: tick.toLowerCase(), label, count }]
              : [];
          },
        );
        const spread = [
          ageHistogramLabels(t).oldest(items[0]?.request.age ?? ""),
          ...parts.map(({ tick, count }) => `${tick} ${String(count)}`),
        ].join(" · ");
        return (
          <section key={key}>
            <div className={css.peopleGroupHead}>
              <h3>
                {name} <span>{items.length}</span>
              </h3>
              <div className={css.peopleAges}>
                {phone && (
                  <StackedBar
                    name={`${name}, by how long they have waited`}
                    parts={parts}
                    legend={false}
                    cells={false}
                  />
                )}
                <span className={css.summary}>{spread}</span>
              </div>
            </div>
            <div className={css.peopleRows}>
              {items.map(({ request, person, canDecide, href }) => {
                const mayAct =
                  isSpace &&
                  Boolean(canDecide) &&
                  navigation.permissions?.has("write_content");
                const destination =
                  !isSpace || mayAct
                    ? peopleRequestHref(base, navigation, request, href)
                    : undefined;
                const actor = actors[person] ?? { name: person };
                const words = `“${request.question}”`;
                const detail = (
                  <>
                    <bdi>Waiting on {person === "You" ? "you" : person}</bdi> ·{" "}
                    <bdi>{request.target.title}</bdi>
                  </>
                );
                const key = `${request.target.spaceId}:${request.id}`;
                if (!destination)
                  return (
                    <div className={css.readOnlyRow} key={key}>
                      <KindMark actor={actor} kind={request.kind} />
                      <div className={css.readOnlyCopy}>
                        <span className={css.summary}>
                          {request.kind} · <LtrValue>{request.age}</LtrValue>
                        </span>
                        <strong dir="auto">{isolateValues(words)}</strong>
                        <span className={css.summary}>{detail}</span>
                      </div>
                    </div>
                  );
                return (
                  <QueueRow
                    key={key}
                    id={request.id}
                    kind={request.kind}
                    phone={phone}
                    actor={actor}
                    href={destination}
                    when={request.age}
                    words={words}
                    detail={detail}
                    detailSuffix={
                      mayAct && person !== "You"
                        ? "you can also decide"
                        : undefined
                    }
                    pressed={false}
                    choose={() => {}}
                    onClick={(event) => {
                      if (!isPlainLinkClick(event)) return;
                      followRouteLink(
                        event,
                        destination,
                        navigation.onNavigate,
                      );
                      close();
                    }}
                  />
                );
              })}
            </div>
          </section>
        );
      })}
    </div>
  );
  return phone && canGoBack ? (
    <PhonePane
      title={title}
      back={isSpace ? "Back to Overview" : "Back to Home"}
      close={close}
    >
      {content}
    </PhonePane>
  ) : (
    <SidePanel
      open
      variant="overlay"
      className={css.peoplePanel}
      label={title}
      onOpenChange={(open) => {
        if (!open) close();
      }}
    >
      {content}
    </SidePanel>
  );
}
