"use client";

import { useTranslations } from "#translator";
import {
  Accordion,
  AccordionHeader,
  AccordionItem,
  AccordionPanel,
  AccordionTrigger,
} from "@lorebay/ui/accordion";
import { Avatar, AvatarFallback } from "@lorebay/ui/avatar";
import { DisplayMenu, useDisplayChoice } from "@lorebay/ui/display-menu";
import type { FilterSelections } from "@lorebay/ui/filter-bar";
import { useFormats } from "@lorebay/ui/format";
import { Icon } from "@lorebay/ui/icon";
import type { KindActor } from "@lorebay/ui/kind-mark";
import { personInitials } from "@lorebay/ui/person-initials";
import { QueueRow } from "@lorebay/ui/queue-row";
import { PhonePane } from "@lorebay/ui/request-pane";
import { SidePanel } from "@lorebay/ui/side-panel";
import { ChevronRight, MoreHorizontal } from "lucide-react";
import { useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { isReleased } from "../../../../capabilities";
import { routePath } from "../../../../routes";
import { FrameWebBase } from "../../../../shell/app-frame";
import { leaveBackStep, useBackStep } from "../../../../shell/back-step";
import {
  allowedRouteHref,
  isPlainLinkClick,
  routeIsVisible,
  type RouteNavigation,
} from "../../../../shell/route-navigation";
import { NoListMatches, PageListState } from "../../../../shell/state-view";
import { needsStepUp, requestHref, type Request } from "../request";
import { askerActor } from "../request-actor";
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

const grouping = ["Person", "Kind", "Goal"] as const;
const orders = ["longest", "newest"] as const;
const displayDefaults = {
  group: "Person",
  sort: "longest",
  facts: { age: false },
};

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
  /** Marks of recipients and askers, by ID where records have one and by name otherwise. */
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
  /** The section that starts open: "yours", or "group:" and the group's ID. */
  defaultExpandedGroup?: string;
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
  defaultExpandedGroup,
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
  const [choice, update, reset] = useDisplayChoice({
    listKind: mode,
    person: readerId,
    defaults: displayDefaults,
    allowedGroups: grouping,
    allowedSorts: orders,
  });
  const [localFilters, setLocalFilters] = useState<FilterSelections>({});
  const [selected, setSelected] = useState<string>();
  const list = useRef<HTMLDivElement>(null);
  const opened = useRef<string>(undefined);
  useEffect(() => {
    if (selected !== undefined) {
      opened.current = selected;
      list.current?.focus();
    } else if (opened.current !== undefined) {
      // A person whose requests are all answered has no row left to focus.
      (
        list.current?.querySelector<HTMLElement>(
          `[data-group="${CSS.escape(opened.current)}"]`,
        ) ?? list.current
      )?.focus();
      opened.current = undefined;
    }
  }, [selected]);
  const hasGoals = !isSpace || source.some(({ goal }) => goal !== undefined);
  const groupings = grouping.filter((group) => hasGoals || group !== "Goal");
  const format = useFormats();
  const groupBy =
    groupings.find((group) => group === (view?.group ?? choice.group)) ??
    "Person";
  const sort = choice.sort ?? "longest";
  const showAge = Boolean(choice.facts.age);
  const filters = view?.filters ?? localFilters;
  const setGroupBy =
    view?.onGroup ??
    ((group: string) => {
      update({ group });
    });
  const setFilters = view?.onFilters ?? setLocalFilters;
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
  const rows = matching(filters).sort((a, b) =>
    sort === "newest"
      ? a.request.minutes - b.request.minutes
      : b.request.minutes - a.request.minutes,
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
        ? (row.personId ?? row.person)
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
    sections.sort(
      (a, b) => format.compare(a.name, b.name) || format.compare(a.key, b.key),
    );
  }
  if (yours.length)
    sections.unshift({
      key: "yours",
      name: t("web.requestPages.waitingOnPeople.yours"),
      items: yours,
    });
  if (
    selected !== undefined &&
    (groupBy !== "Person" || !sections.some(({ key }) => key === selected))
  )
    setSelected(undefined);
  useBackStep(
    phone && groupBy === "Person" && selected !== undefined,
    true,
    () => {
      setSelected(undefined);
      return false;
    },
  );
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
  const byPerson = groupBy === "Person";
  const drills = phone && canGoBack && byPerson;
  const openGroup = drills
    ? sections.find(({ key }) => key === selected)
    : undefined;
  const ages = (openGroup?.items ?? rows).map(({ request }) => request.minutes);
  const readerName = (own: PeopleRequest) =>
    (readerId !== undefined ? actors[readerId]?.name : undefined) ??
    actors.You?.name ??
    own.request.assignedTo ??
    own.person;
  const personHead = ({ key, name, items }: (typeof sections)[number]) => {
    const holding = items.filter(({ request }) => request.blocking).length;
    const face = key === "yours" && items[0] ? readerName(items[0]) : name;
    return (
      <>
        <Avatar size="md" aria-hidden="true">
          <AvatarFallback>{personInitials(face)}</AvatarFallback>
        </Avatar>
        <span className={css.personWords}>
          <bdi className={css.personName}>{name}</bdi>{" "}
          <span className={css.personCount}>
            {holding
              ? t("web.requestPages.waitingOnPeople.personCountBlocking", {
                  count: items.length,
                  blocking: holding,
                })
              : format.number(items.length)}
          </span>
        </span>
      </>
    );
  };
  const requestRows = (items: readonly PeopleRequest[]) => (
    <div className={css.peopleRows}>
      {items.map((row) => {
        const { request, person, canDecide, href } = row;
        const reader = isReader(row);
        const acts =
          isSpace &&
          Boolean(canDecide) &&
          (mayAct ?? navigation.permissions?.has("write_content"));
        const destination =
          !isSpace || acts
            ? peopleRequestHref(base, navigation, request, href)
            : undefined;
        return (
          <QueueRow
            key={`${request.target.spaceId}:${request.id}`}
            variant="compact"
            singleLine
            showDetailOnPhone
            id={request.id}
            kind={request.kind}
            phone={phone}
            actor={askerActor(request, actors)}
            href={destination}
            readOnly={!destination}
            when={request.age}
            minutes={request.minutes}
            showAge={showAge}
            words={request.fullTitle ?? request.question}
            detail={t.rich("web.requestPages.waitingOnPeople.detail", {
              grouping: byPerson ? "person" : "other",
              who: reader ? "you" : "other",
              name: person,
              asker: request.askerLabel ?? request.asker,
              blocking: request.blocking ? "yes" : "no",
              bdi: (chunks) => <bdi>{chunks}</bdi>,
            })}
            detailSuffix={
              acts && !reader
                ? t("web.requestPages.waitingOnPeople.alsoDecide")
                : undefined
            }
            pressed={false}
            choose={() => {}}
            onClick={(event) => {
              const { onNavigate } = navigation;
              if (!destination || !onNavigate || !isPlainLinkClick(event))
                return;
              event.preventDefault();
              // Going back from a person's step would cancel an earlier navigation.
              void leaveBackStep().then(() => {
                onNavigate(destination);
                close();
              });
            }}
          />
        );
      })}
    </div>
  );
  const displayMenu =
    !failure && source.length > 0 ? (
      <DisplayMenu
        presentation={phone ? "sheet" : "popover"}
        iconOnly
        triggerIcon={phone ? MoreHorizontal : undefined}
        groups={{
          options: groupings.map((group) => ({
            id: group,
            label: t("web.requestPages.waitingOnPeople.groupBy", { group }),
          })),
          value: groupBy,
          onChange: setGroupBy,
        }}
        sorts={{
          options: [
            {
              id: "longest",
              label: t("web.requestPages.waitingOnPeople.orderLongestWait"),
            },
            {
              id: "newest",
              label: t("web.requestPages.waitingOnPeople.orderNewest"),
            },
          ],
          value: sort,
          onChange: (order) => {
            update({ sort: order });
          },
        }}
        facts={[
          {
            id: "age",
            label: t("web.requestPages.waitingOnPeople.showAge"),
            shown: showAge,
          },
        ]}
        onFactChange={(id, shown) => {
          update({ facts: { [id]: shown } });
        }}
        filters={filterFields.map(({ id, label, options }) => ({
          multiple: true,
          id,
          label,
          options: options.map(({ value, label, count }) => ({
            id: value,
            label,
            count,
          })),
          values: filters[id] ?? [],
          onValuesChange: (values) => {
            setFilters({ ...filters, [id]: values });
          },
        }))}
        changed={
          groupBy !== "Person" ||
          sort !== "longest" ||
          showAge ||
          Object.values(filters).some((values) => values.length > 0)
        }
        onReset={() => {
          reset();
          setSelected(undefined);
          setLocalFilters({});
          view?.onGroup("Person");
          view?.onFilters({});
        }}
      />
    ) : null;
  const content: ReactNode = (
    <div
      className={css.people}
      data-phone={(phone && canGoBack) || undefined}
      ref={list}
      tabIndex={-1}
    >
      {failure}
      {!failure && showAge && ages.length > 0 && (
        <p className={css.oldest}>
          {t("web.requestPages.waitingOnPeople.oldestAge", {
            age: format.age(Math.max(...ages), "words"),
          })}
        </p>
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
      {failure ? null : openGroup ? (
        requestRows(openGroup.items)
      ) : drills ? (
        <ul className={css.persons}>
          {sections.map((section) => (
            <li className={css.person} key={section.key}>
              <button
                type="button"
                className={css.personTrigger}
                data-group={section.key}
                onClick={() => {
                  setSelected(section.key);
                }}
              >
                <span className={css.personHead}>{personHead(section)}</span>
                <Icon icon={ChevronRight} size="sm" className={css.chevron} />
              </button>
            </li>
          ))}
        </ul>
      ) : byPerson ? (
        <Accordion
          multiple
          className={css.persons}
          defaultValue={defaultExpandedGroup ? [defaultExpandedGroup] : []}
        >
          {sections.map((section) => (
            <AccordionItem
              className={css.person}
              value={section.key}
              key={section.key}
            >
              <AccordionHeader className={css.personHeading}>
                <AccordionTrigger className={css.personTrigger}>
                  <span className={css.personHead}>{personHead(section)}</span>
                </AccordionTrigger>
              </AccordionHeader>
              <AccordionPanel className={css.personPanel}>
                {requestRows(section.items)}
              </AccordionPanel>
            </AccordionItem>
          ))}
        </Accordion>
      ) : (
        sections.map(({ key, name, items }) => (
          <section key={key}>
            <h3 className={css.peopleGroupHead}>
              <bdi>{name}</bdi> <span>{format.number(items.length)}</span>
            </h3>
            {requestRows(items)}
          </section>
        ))
      )}
    </div>
  );
  return phone && canGoBack ? (
    <PhonePane
      showTitle
      keepTabs
      title={openGroup?.name ?? title}
      back={
        openGroup
          ? t("web.requestPages.waitingOnPeople.backPeople")
          : isSpace
            ? t("web.requestPages.waitingOnPeople.backOverview")
            : t("web.requestPages.waitingOnPeople.backHome")
      }
      close={
        openGroup
          ? () => {
              setSelected(undefined);
            }
          : close
      }
      moreActions={displayMenu}
    >
      {content}
    </PhonePane>
  ) : (
    <SidePanel
      open
      variant="record"
      floating
      className={css.peoplePanel}
      label={title}
      recordHeader={{
        title: <span className={css.panelTitle}>{title}</span>,
        actions: displayMenu,
      }}
      phoneActions={displayMenu}
      onOpenChange={(open) => {
        if (!open) close();
      }}
    >
      {content}
    </SidePanel>
  );
}
