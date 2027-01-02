"use client";

import { useTranslations } from "#translator";
import { Ellipsis } from "lucide-react";
import {
  Accordion,
  AccordionHeader,
  AccordionItem,
  AccordionPanel,
  AccordionTrigger,
} from "@lorebay/ui/accordion";
import { Avatar, AvatarFallback } from "@lorebay/ui/avatar";
import { AgentMark } from "@lorebay/ui/agent-mark";
import { DisplayMenu } from "@lorebay/ui/display-menu";
import { personInitials } from "@lorebay/ui/person-initials";
import { useFormats } from "@lorebay/ui/format";
import { ageHistogramLabels, countWaitAges } from "@lorebay/ui/age-histogram";
import { isolateValues } from "@lorebay/ui/ltr-value";
import { type FilterSelections } from "@lorebay/ui/filter-bar";
import { KindMark, type KindActor } from "@lorebay/ui/kind-mark";
import { SidePanel } from "@lorebay/ui/side-panel";
import { QueueRow } from "@lorebay/ui/queue-row";
import { PhonePane } from "@lorebay/ui/request-pane";
import { scrollFadeClass, useBlockScrollFade } from "@lorebay/ui/scroll-area";
import { VerbCounts } from "@lorebay/ui/verb-counts";
import { useContext, useState, type ReactNode } from "react";
import { z } from "zod";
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
  /** The recipient's ID. It decides who is who, and `person` is only shown. */
  personId?: string;
  goal?: string;
  canDecide?: boolean;
  href?: string;
};

const verbByKind = {
  Question: { key: "answer" },
  Approval: { key: "approve" },
  Review: { key: "review" },
  "Goal decision": { key: "decide" },
} as const;

export function countPeopleRequestVerbs(requests: readonly Request[]) {
  return Object.entries(verbByKind).flatMap(([kind, { key: verb }]) => {
    const count = requests.filter((request) => request.kind === kind).length;
    return count ? [{ verb, count }] : [];
  });
}

const grouping = ["Kind", "Person", "Goal"] as const;
const displayChoices = z.object({
  group: z.enum(grouping),
  newestFirst: z.boolean(),
  showAge: z.boolean(),
  filters: z.record(z.string(), z.array(z.string())),
});
type DisplayChoices = Omit<z.infer<typeof displayChoices>, "filters"> & {
  filters: FilterSelections;
};

function readDisplay(key: string | undefined): DisplayChoices {
  if (key)
    try {
      const result = displayChoices.safeParse(
        JSON.parse(window.localStorage.getItem(key) ?? "null"),
      );
      if (result.success) return result.data;
    } catch {
      // Storage can be unavailable when the browser blocks it.
    }
  return { group: "Person", newestFirst: false, showAge: false, filters: {} };
}

const named = (value: string) => ({ value, label: value });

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
  const id = request.targetRequestId ?? request.id;
  const focused = allowedRouteHref(base, navigation, projectedHref, "request", {
    spaceId,
    params: { key: id },
  });
  // The request's own page is there without the focused view; a target's is not.
  if (focused || !isReleased("focused_view", navigation.released))
    return focused;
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
  /** Recipients' marks, by `personId` where records have one and by `person` otherwise. */
  actors: Readonly<Record<string, KindActor>>;
  /** The reader's ID. Without it, a `person` of "You" marks the reader's own. */
  readerId?: string;
  /** Whether the reader may write in this space. Without it, the organization's permission says. */
  mayAct?: boolean;
  navigation: RouteNavigation;
  webBase?: string;
  spaceId?: string;
  /** Stands for the list when it couldn't be read. */
  failure?: ReactNode;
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
  readerId,
  mayAct,
  navigation,
  webBase,
  spaceId,
  view,
  failure,
}: PeoplePanelProps) {
  const t = useTranslations();
  const inheritedBase = useContext(FrameWebBase);
  const base = webBase ?? inheritedBase;
  const isSpace = mode === "waiting-on-people";
  const title = isSpace
    ? t("web.requestPages.waitingOnPeople.titleSpace")
    : t("web.requestPages.waitingOnPeople.titleAsked");
  const parent = isSpace ? "space" : "home";
  const noGoalLabel = t("web.requestPages.waitingOnPeople.noGoal");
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
  const displayKey =
    readerId && spaceId
      ? `lorebay.display.waiting-on-people.${spaceId}.${readerId}`
      : undefined;
  const [choices, setChoices] = useState(() => readDisplay(displayKey));
  const { newestFirst, showAge } = choices;
  const scroll = useBlockScrollFade(phone);
  function updateDisplay(patch: Partial<DisplayChoices>) {
    const next = { ...choices, ...patch };
    setChoices(next);
    if (displayKey)
      try {
        window.localStorage.setItem(displayKey, JSON.stringify(next));
      } catch {
        // Keep the current panel usable if storage refuses the write.
      }
  }
  const hasGoals = !isSpace || source.some(({ goal }) => goal !== undefined);
  const groupings = grouping.filter((group) => hasGoals || group !== "Goal");
  const format = useFormats();
  const groupBy =
    groupings.find((group) => group === (view?.group ?? choices.group)) ??
    "Person";
  const filters = view?.filters ?? choices.filters;
  const setFilters =
    view?.onFilters ?? ((filters) => updateDisplay({ filters }));
  const byId =
    readerId !== undefined || source.some(({ request }) => request.askerId);
  const fields = [
    ...(isSpace
      ? hasGoals
        ? [
            {
              id: "goal",
              label: t("web.requestPages.waitingOnPeople.filterGoal"),
              read: (entry: PeopleRequest) =>
                entry.goal
                  ? named(entry.goal)
                  : { value: "No goal", label: noGoalLabel },
            },
          ]
        : []
      : [
          {
            id: "space",
            label: t("web.requestPages.waitingOnPeople.filterSpace"),
            read: (entry: PeopleRequest) => ({
              value: entry.request.target.spaceId,
              label: spaces[entry.request.target.spaceId]?.name ?? "",
            }),
          },
        ]),
    {
      id: "agent",
      label: t("web.requestPages.waitingOnPeople.filterAgent"),
      read: ({
        request: { asker, askerLabel, askerId, person },
      }: PeopleRequest) => {
        if (person) return;
        const label = askerLabel ?? asker;
        if (askerId) return { value: askerId, label };
        return byId ? undefined : named(label);
      },
    },
    {
      id: "kind",
      label: t("web.requestPages.waitingOnPeople.filterKind"),
      read: (entry: PeopleRequest) => ({
        value: entry.request.kind,
        label: t("web.requests.name.spaceOnlyUnnamed", {
          kind: entry.request.kind,
        }),
      }),
    },
  ];
  const filterFields = fields.map(({ id, label, read }) => {
    const options = new Map<
      string,
      { value: string; label: string; count: number }
    >();
    for (const entry of source) {
      const option = read(entry);
      if (!option) continue;
      const count = (options.get(option.value)?.count ?? 0) + 1;
      options.set(option.value, { ...option, count });
    }
    return {
      id,
      label,
      options: [...options.values()].sort((a, b) =>
        format.compare(a.label, b.label),
      ),
    };
  });
  const matching = (selections: FilterSelections) =>
    source.filter((entry) =>
      fields.every(({ id, read }) => {
        const selected = selections[id];
        const value = read(entry)?.value;
        return (
          !selected?.length || (value !== undefined && selected.includes(value))
        );
      }),
    );
  const rows = matching(filters).sort(
    (a, b) => (newestFirst ? 1 : -1) * (a.request.minutes - b.request.minutes),
  );
  const isReader = ({ person, personId }: PeopleRequest) =>
    readerId === undefined && personId === undefined
      ? person === "You"
      : readerId !== undefined && personId === readerId;
  const yours: PeopleRequest[] = [];
  const groups = new Map<string, { name: string; items: PeopleRequest[] }>();
  for (const row of rows) {
    if (isSpace && isReader(row)) {
      yours.push(row);
      continue;
    }
    const kindKey = verbByKind[row.request.kind].key;
    const name =
      groupBy === "Person"
        ? row.person
        : groupBy === "Goal"
          ? (row.goal ?? noGoalLabel)
          : t("web.requestPages.waitingOnPeople.heading", { kind: kindKey });
    const key =
      groupBy === "Person"
        ? row.personId
          ? `person:${row.personId}`
          : isSpace && !row.request.assignedTo
            ? "unassigned"
            : `request:${row.request.id}`
        : groupBy === "Goal"
          ? (row.goal ?? "No goal")
          : kindKey;
    const group = groups.get(key);
    if (group) group.items.push(row);
    else groups.set(key, { name, items: [row] });
  }
  const sections = Array.from(groups, ([key, group]) => ({
    key: `group:${key}`,
    ...group,
  }));
  if (groupBy === "Person") {
    sections.sort((a, b) => format.compare(a.name, b.name));
  }
  if (yours.length)
    sections.unshift({
      key: "yours",
      name: t("web.requestPages.waitingOnPeople.you"),
      items: yours,
    });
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
  const display = source.length > 0 && (
    <DisplayMenu
      iconOnly
      presentation={phone ? "sheet" : "popover"}
      triggerIcon={phone ? Ellipsis : undefined}
      groups={{
        value: groupBy,
        options: groupings.map((id) => ({
          id,
          label: t("web.requestPages.waitingOnPeople.groupBy", { group: id }),
        })),
        onChange: (value) => {
          const group = grouping.find((group) => group === value);
          if (group) {
            if (view) view.onGroup(group);
            else updateDisplay({ group });
          }
        },
      }}
      sorts={{
        value: newestFirst ? "newest" : "oldest",
        options: [
          {
            id: "oldest",
            label: t("web.requestPages.waitingOnPeople.oldestFirst"),
          },
          {
            id: "newest",
            label: t("web.requestPages.waitingOnPeople.newestFirst"),
          },
        ],
        onChange: (value) => {
          updateDisplay({ newestFirst: value === "newest" });
        },
      }}
      facts={[
        {
          id: "age",
          label: t("web.requestPages.waitingOnPeople.age"),
          shown: showAge,
        },
      ]}
      onFactChange={(_, shown) => {
        updateDisplay({ showAge: shown });
      }}
      filters={filterFields.map(({ id, label, options }) => ({
        id,
        label,
        multiple: true,
        options: options.map(({ value, ...option }) => ({
          id: value,
          ...option,
        })),
        values: filters[id] ?? [],
        onValuesChange: (values) => {
          setFilters({ ...filters, [id]: values });
        },
      }))}
    />
  );
  const Groups = groupBy === "Person" ? Accordion : "div";
  const content: ReactNode = (
    <div
      className={phone ? `${css.people} ${scrollFadeClass}` : css.people}
      ref={scroll}
      data-phone={phone || undefined}
      role={phone ? "region" : undefined}
      aria-label={phone ? title : undefined}
      tabIndex={phone ? 0 : undefined}
    >
      {failure}
      {source.length > 0 && (!isSpace || groupBy !== "Person") && (
        <div className={css.peopleSummary} role="status">
          <span className={css.summary}>
            {t("web.requestPages.waitingOnPeople.waitingCount", {
              countNumber: rows.length,
              count: format.number(rows.length, { useGrouping: false }),
            })}
            {isSpace && blocking > 0 && (
              <>
                {" · "}
                {t("web.requestPages.waitingOnPeople.blockingCount", {
                  countNumber: blocking,
                  count: format.number(blocking, { useGrouping: false }),
                })}
              </>
            )}
          </span>
          <VerbCounts phone={phone} counts={counts} />
        </div>
      )}
      {!failure &&
        rows.length === 0 &&
        (source.length ? (
          <NoListMatches
            message={t("web.requestPages.waitingOnPeople.noMatches")}
            onClear={() => {
              setFilters({});
            }}
          />
        ) : (
          <PageListState
            title={
              isSpace
                ? t("web.requestPages.waitingOnPeople.emptySpaceTitle")
                : t("web.requestPages.waitingOnPeople.emptyAskedTitle")
            }
            line={
              isSpace
                ? t("web.requestPages.waitingOnPeople.emptySpaceLine")
                : t("web.requestPages.waitingOnPeople.emptyAskedLine")
            }
          />
        ))}
      <Groups key={groupBy}>
        {sections.map(({ key, name, items }) => {
          const blocked = items.filter(
            ({ request }) => request.blocking,
          ).length;
          const oldest = Math.max(
            ...items.map(({ request }) => request.minutes),
          );
          const spread =
            showAge &&
            format.list(
              [
                ageHistogramLabels(t).oldest(format.age(oldest, "words")),
                ...Object.entries(
                  countWaitAges(items.map(({ request }) => request.minutes)),
                ).flatMap(([bucket, count]) =>
                  count
                    ? [
                        t("web.requestPages.waitingOnPeople.ageBucket", {
                          bucket,
                          count,
                        }),
                      ]
                    : [],
                ),
              ],
              "comma",
            );
          const entries = items.map((row) => {
            const { request, canDecide, href } = row;
            const acts =
              isSpace &&
              Boolean(canDecide) &&
              (mayAct ?? navigation.permissions?.has("write_content"));
            return {
              row,
              acts,
              destination:
                !isSpace || acts
                  ? peopleRequestHref(base, navigation, request, href)
                  : undefined,
              words: t("web.requestPages.waitingOnPeople.quotedWords", {
                question: request.question,
              }),
            };
          });
          const waitingWords = entries.flatMap(({ destination, words }) =>
            destination ? [words] : [],
          );
          const lead = items[0];
          const person =
            lead && (actors[lead.personId ?? lead.person]?.name ?? lead.person);
          const label = t("web.requestPages.waitingOnPeople.personCount", {
            count: items.length,
            blocked,
          });
          const requestRows = (
            <div className={css.peopleRows}>
              {spread && <p className={css.summary}>{spread}</p>}
              {entries.map(({ row, acts, destination, words }) => {
                const { request, person, personId } = row;
                const key = `${request.target.spaceId}:${request.id}`;
                function open(event: React.MouseEvent<HTMLElement>) {
                  if (!destination || !isPlainLinkClick(event)) return;
                  followRouteLink(event, destination, navigation.onNavigate);
                  close();
                }
                if (isSpace && groupBy === "Person") {
                  const asker = request.askerLabel ?? request.asker;
                  const Row = destination ? "a" : "div";
                  return (
                    <Row
                      key={key}
                      href={destination}
                      onClick={destination ? open : undefined}
                      className={css.requestRow}
                    >
                      {request.person ? (
                        <Avatar size="md" aria-hidden="true">
                          <AvatarFallback>
                            {personInitials(asker, 2)}
                          </AvatarFallback>
                        </Avatar>
                      ) : (
                        <AgentMark
                          name={asker}
                          bareName={request.asker}
                          harness={request.askerHarness}
                          badge="corner"
                          size="md"
                          hideName
                          nested
                        />
                      )}
                      <div className={css.readOnlyCopy}>
                        <strong dir="auto">
                          {isolateValues(request.fullTitle || request.question)}
                        </strong>
                        <span>
                          {request.blocking ? (
                            t.rich(
                              "web.requestPages.waitingOnPeople.askerBlocking",
                              {
                                name: asker,
                                bdi: (chunks) => <bdi>{chunks}</bdi>,
                              },
                            )
                          ) : (
                            <bdi>{asker}</bdi>
                          )}
                        </span>
                      </div>
                      {request.minutes >= 24 * 60 && (
                        <bdi className={css.summary}>
                          {format.age(request.minutes, "words")}
                        </bdi>
                      )}
                    </Row>
                  );
                }
                const reader = isReader(row);
                const actor = actors[personId ?? person] ?? { name: person };
                const detail = t.rich(
                  "web.requestPages.waitingOnPeople.detail",
                  {
                    who: reader ? "you" : "other",
                    name: person,
                    target: request.target.title,
                    bdi: (chunks) => <bdi>{chunks}</bdi>,
                  },
                );
                if (!destination)
                  return (
                    <div className={css.readOnlyRow} key={key}>
                      <KindMark
                        actor={actor}
                        kind={request.kind}
                        className={css.readOnlyMark}
                      />
                      <div className={css.readOnlyCopy}>
                        <span className={css.readOnlyMeta}>
                          {t("web.requests.name.spaceOnlyUnnamed", {
                            kind: request.kind,
                          })}
                          <bdi>{format.age(request.minutes, "words")}</bdi>
                        </span>
                        <strong dir="auto">{isolateValues(words)}</strong>
                        <span>{detail}</span>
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
                    when={format.age(request.minutes, "words")}
                    words={words}
                    waitingWords={waitingWords}
                    detail={detail}
                    detailSuffix={
                      acts && !reader
                        ? t("web.requestPages.waitingOnPeople.alsoDecide")
                        : undefined
                    }
                    pressed={false}
                    choose={() => {}}
                    onClick={open}
                  />
                );
              })}
            </div>
          );
          return groupBy === "Person" ? (
            <AccordionItem key={key} value={key}>
              <AccordionHeader>
                <AccordionTrigger className={css.personTrigger}>
                  <span className={css.personLine}>
                    <Avatar size="md" aria-hidden="true">
                      <AvatarFallback>
                        {personInitials(person ?? name, 2)}
                      </AvatarFallback>
                    </Avatar>
                    <bdi>{name}</bdi>
                    <span className={css.summary}>{label}</span>
                  </span>
                </AccordionTrigger>
              </AccordionHeader>
              <AccordionPanel className={css.personPanel}>
                {requestRows}
              </AccordionPanel>
            </AccordionItem>
          ) : (
            <section key={key}>
              <h3 className={css.groupHeading}>
                <bdi>{name}</bdi> {label}
              </h3>
              {requestRows}
            </section>
          );
        })}
      </Groups>
    </div>
  );
  return phone && canGoBack ? (
    <PhonePane
      title={title}
      showTitle
      back={
        isSpace
          ? t("web.requestPages.waitingOnPeople.backOverview")
          : t("web.requestPages.waitingOnPeople.backHome")
      }
      close={close}
      moreActions={display}
    >
      {content}
    </PhonePane>
  ) : (
    <SidePanel
      open
      variant="record"
      recordHeader={{ title, actions: display }}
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
