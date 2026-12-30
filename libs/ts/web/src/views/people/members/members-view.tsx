"use client";

import type { Translate } from "@lorebay/ui/messages";
import {
  DisplayMenu,
  useDisplayChoice,
  type DisplayMenuProps,
} from "@lorebay/ui/display-menu";
import { IconButton } from "@lorebay/ui/icon-button";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from "@lorebay/ui/segmented-control";
import { SidePanel } from "@lorebay/ui/side-panel";
import { Ellipsis, Search } from "lucide-react";
import { Card } from "@lorebay/ui/card";
import { FrameOfflineNotice } from "../../../shell/frame-offline-notice";
import { Delayed } from "@lorebay/ui/delayed";
import { FilterBar } from "@lorebay/ui/filter-bar";
import {
  Pagination,
  PaginationItem,
  PaginationList,
  PaginationNext,
  PaginationPrevious,
  type PaginationLabels,
} from "@lorebay/ui/pagination";
import { SearchField } from "@lorebay/ui/search-field";
import { Skeleton } from "@lorebay/ui/skeleton";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import {
  useContext,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { useTranslations } from "#translator";
import { coreRoleList } from "../../../core-roles";
import { releasedRoles, type HostRole } from "../../../host";
import { FrameWebBase, PhoneWorkspaceFooter } from "../../../shell/app-frame";
import { useWebSettings } from "../../../shell/web-settings";
import { filled, type MemberDisplayColumn } from "../../../slots";
import {
  NoListMatches,
  OfflineNotice,
  PageListState,
} from "../../../shell/state-view";
import { MemberRoster } from "./member-roster";
import {
  peopleHref,
  peopleText,
  type MemberRecord,
  type MembersAvailability,
  type MembersFilters,
  type PeopleNamespace,
  type PeopleNavigation,
} from "./model";
import styles from "./members.module.css";

export interface MembersViewProps extends PeopleNavigation {
  namespace: PeopleNamespace;
  viewerId: string;
  roles: readonly HostRole[];
  /** One authorized page in caller order, after filtering and ordering. */
  members: readonly MemberRecord[];
  phone?: boolean;
  filters: MembersFilters;
  /** The caller applies the filters and restarts the cursor at the first page. */
  onFiltersChange: (filters: MembersFilters) => void;
  page: { number: number; size: number } & (
    { total: number } | { hasNext: boolean }
  );
  /** The caller resolves the page number to a cursor in the current filtered result. */
  onPageChange: (page: number) => void;
  selectedMemberId?: string;
  selectedUsername?: string;
  /** The selected record, when this list and the record share a layout. */
  children?: ReactNode;
  availability?: MembersAvailability;
  onRetry?: () => void;
  membersHeader?: ReactNode;
  membersAction?: ReactNode;
  membersWaiting?: ReactNode;
  memberColumns?: readonly MemberDisplayColumn[];
  hostOrdered?: boolean;
  activePeopleCount?: number;
  activeAgentsCount?: number;
  canReadRegistry?: boolean;
  renderFrame?: (body: ReactNode, headerAction: ReactNode) => ReactNode;
  memberRowEnd?: Readonly<Record<string, ReactNode>>;
  membersFooter?: ReactNode;
}

function isHostRole(role: string | undefined) {
  return role !== undefined && role !== "admin" && role !== "member";
}

const paginationLabels = (t: Translate, former: boolean): PaginationLabels => ({
  previous: t("web.people.membersView.previous"),
  previousPage: t("web.people.membersView.previousPage"),
  next: t("web.people.membersView.next"),
  nextPage: t("web.people.membersView.nextPage"),
  page: (page) => t("web.people.membersView.pageLabel", { page }),
  range: (range, total) =>
    t.rich("web.people.membersView.range", {
      range: () => range,
      total: () => total,
      former: former ? "yes" : "no",
    }),
});

export function RosterLoading({ phone = false }: { phone?: boolean }) {
  const t = useTranslations();
  return (
    <div role="status">
      <Delayed>
        <VisuallyHidden>
          {t("web.people.membersView.loadingMembers")}
        </VisuallyHidden>
        <Card className={styles.list}>
          <ul
            className={styles.rows}
            data-phone={phone || undefined}
            aria-busy="true"
          >
            {[1, 2, 3, 4, 5, 6].map((row) => (
              <li className={styles.loadingRow} key={row}>
                <Skeleton shape="circle" className={styles.loadingFace} />
                <Skeleton className={styles.loadingName} />
                <Skeleton className={styles.loadingRole} />
              </li>
            ))}
          </ul>
        </Card>
      </Delayed>
    </div>
  );
}

export function MembersView({
  namespace,
  viewerId,
  roles,
  members,
  phone = false,
  filters,
  onFiltersChange,
  page,
  onPageChange,
  selectedMemberId,
  selectedUsername,
  children,
  availability = "ready",
  onRetry,
  membersHeader,
  membersAction,
  membersWaiting,
  memberColumns = [],
  hostOrdered = false,
  activePeopleCount,
  activeAgentsCount,
  canReadRegistry = activeAgentsCount !== undefined,
  renderFrame = (body, action) => (
    <>
      {action}
      {body}
    </>
  ),
  memberRowEnd,
  membersFooter,
  webBase,
  ...navigation
}: MembersViewProps) {
  const t = useTranslations();
  const frameBase = useContext(FrameWebBase);
  const content = useRef<HTMLDivElement>(null);
  const roster = useRef<HTMLElement>(null);
  const search = useRef<HTMLInputElement>(null);
  const selection = selectedMemberId ?? selectedUsername;
  const selectionAttribute = selectedMemberId
    ? "data-member-id"
    : "data-member";
  const previousSelection = useRef({
    selection,
    attribute: selectionAttribute,
  });
  const focusRecord = useRef(false);
  const query = filters.q ?? "";
  const [findOpen, setFindOpen] = useState(false);
  const [displayOpen, setDisplayOpen] = useState(false);
  const more = useRef<HTMLButtonElement>(null);
  const searchButton = useRef<HTMLButtonElement>(null);
  const returnFocus = useRef<HTMLElement | null>(null);
  const searchAfter = useWebSettings().lists.searchAfter;
  const [choice, updateDisplay, resetDisplay] = useDisplayChoice({
    listKind: "members",
    person: viewerId,
    defaults: {
      sort: "name",
      facts: {
        work: false,
        former: false,
        ...Object.fromEntries(
          memberColumns.map(({ id }) => [`column:${id}`, false]),
        ),
      },
    },
    allowedSorts: ["name", "role"],
  });
  const sort = hostOrdered ? undefined : (filters.sort ?? "name");
  const savedSort = choice.sort === "role" ? "role" : undefined;
  const storedFormer = choice.facts.former;
  const shownColumns = memberColumns.filter(
    ({ id }) => choice.facts[`column:${id}`],
  );
  const hrefs = {
    released: navigation.released,
    restrictedTo: navigation.restrictedTo,
    webBase: webBase ?? frameBase,
  };
  const back = peopleHref("members", { namespace: namespace.slug }, hrefs);
  const registry =
    canReadRegistry &&
    peopleHref("agent_registry", { namespace: namespace.slug }, hrefs);
  function follow(href: string) {
    if (navigation.onNavigate) navigation.onNavigate(href);
    else window.location.assign(href);
  }
  function openFind() {
    setFindOpen(true);
    requestAnimationFrame(() => search.current?.focus());
  }
  const role = filters.role;
  const availableRoles = releasedRoles(roles, navigation.released).filter(
    ({ id }) => hostOrdered || !isHostRole(id),
  );
  const currentRole =
    role && !availableRoles.some(({ id }) => id === role)
      ? {
          value: `role:${role}`,
          label: peopleText(
            t,
            roles.find(({ id }) => id === role)?.label ??
              coreRoleList(t).find(({ id }) => id === role)?.label ??
              t("web.people.membersView.currentRole"),
          ),
        }
      : undefined;
  const roleChoices = [
    ...availableRoles.map(({ id, label }) => ({
      value: `role:${id}`,
      label: peopleText(t, label),
    })),
    ...(currentRole ? [currentRole] : []),
  ];
  const former = filters.former ?? false;
  const labels = paginationLabels(t, former);
  const showTools =
    findOpen ||
    Boolean(query || role || former) ||
    (activePeopleCount ?? members.length) > searchAfter;
  const displayLabel = t("web.people.membersView.display");
  const actionLabel = t("web.people.membersView.actions");

  useEffect(() => {
    if (availability !== "ready") return;
    const restoreSort =
      !hostOrdered && filters.sort === undefined && savedSort !== undefined;
    const restoreFormer =
      filters.former === undefined && storedFormer && !isHostRole(filters.role);
    if (restoreSort || restoreFormer) {
      onFiltersChange({
        ...filters,
        sort: restoreSort ? savedSort : filters.sort,
        former: restoreFormer ? true : filters.former,
      });
    }
  }, [
    availability,
    filters,
    hostOrdered,
    onFiltersChange,
    savedSort,
    storedFormer,
  ]);

  const display: DisplayMenuProps = {
    presentation: phone ? "sheet" : "popover",
    open: displayOpen,
    onOpenChange: setDisplayOpen,
    finalFocus: phone ? () => more.current : undefined,
    sorts: sort && {
      value: sort,
      options: [
        { id: "name", label: t("web.people.membersView.name") },
        { id: "role", label: t("web.people.membersView.role") },
      ],
      onChange: (id) => {
        const sort = id === "role" ? "role" : "name";
        updateDisplay({ sort });
        onFiltersChange({ ...filters, sort, former });
      },
    },
    facts: [
      ...(!phone
        ? [
            {
              id: "work",
              label: t("web.people.membersView.work"),
              shown: Boolean(choice.facts.work),
            },
            ...memberColumns.map(({ id, label }) => ({
              id: `column:${id}`,
              label,
              shown: Boolean(choice.facts[`column:${id}`]),
            })),
          ]
        : []),
      {
        id: "former",
        label: t("web.people.membersView.formerMembers"),
        shown: former,
      },
    ],
    onFactChange: (id, shown) => {
      updateDisplay({ facts: { [id]: shown } });
      if (id === "former")
        onFiltersChange({
          ...filters,
          sort,
          former: shown,
          role: shown && isHostRole(role) ? undefined : role,
        });
    },
    changed:
      sort === "role" ||
      former ||
      (!phone && (Boolean(choice.facts.work) || shownColumns.length > 0)),
    onReset: () => {
      resetDisplay();
      onFiltersChange({
        ...filters,
        sort: hostOrdered ? undefined : "name",
        former: false,
      });
    },
  };
  const searchAction = (
    <IconButton
      data-section-search
      ref={searchButton}
      icon={Search}
      label={t("web.people.membersView.findByName")}
      onClick={openFind}
    />
  );
  const headActions = (
    <div className={styles.headActions}>
      {!phone && !showTools && searchAction}
      {phone ? (
        <Menu presentation="sheet">
          <MenuTrigger
            ref={more}
            render={
              <IconButton
                data-section-search={showTools ? undefined : ""}
                icon={Ellipsis}
                label={actionLabel}
              />
            }
          />
          <MenuContent aria-label={actionLabel}>
            <MenuItem
              onSelect={() => {
                setDisplayOpen(true);
              }}
            >
              {displayLabel}
            </MenuItem>
            <MenuItem onSelect={openFind}>
              {t("web.people.membersView.findAMemberByName")}
            </MenuItem>
          </MenuContent>
        </Menu>
      ) : (
        <>
          <DisplayMenu {...display} />
          {membersAction}
        </>
      )}
    </div>
  );
  const hasNext =
    "hasNext" in page ? page.hasNext : page.number * page.size < page.total;
  const paginated = page.number > 1 || hasNext;
  const showRange = paginated || !registry || Boolean(query || role || former);

  useLayoutEffect(() => {
    const previous = previousSelection.current;
    if (
      previous.selection !== selection ||
      previous.attribute !== selectionAttribute
    ) {
      previousSelection.current = { selection, attribute: selectionAttribute };
      const row =
        selection &&
        roster.current?.querySelector<HTMLElement>(
          `[${selectionAttribute}="${CSS.escape(selection)}"]`,
        );
      if (selection) {
        returnFocus.current =
          row || search.current || searchButton.current || more.current;
      }
      focusRecord.current = !previous.selection && Boolean(selection);
      if (phone && previous.selection && !selection) {
        const row = roster.current?.querySelector<HTMLAnchorElement>(
          `[${previous.attribute}="${CSS.escape(previous.selection)}"]`,
        );
        (
          row ??
          search.current ??
          searchButton.current ??
          more.current
        )?.focus();
      }
    }

    const pane = content.current;
    if (!focusRecord.current || !children || !pane) return;

    if (!roster.current?.checkVisibility()) {
      const heading = pane.querySelector<HTMLElement>("[data-pane-heading]");
      if (!heading) return;
      if (
        document.activeElement === document.body ||
        roster.current?.contains(document.activeElement)
      )
        heading.focus();
    }
    focusRecord.current = false;
  });

  if (children && (phone || !back))
    return renderFrame(
      <div className={styles.content} ref={content}>
        {children}
      </div>,
      null,
    );
  return renderFrame(
    <div className={styles.content} ref={content}>
      {availability !== "stale" && <FrameOfflineNotice />}
      <section
        className={styles.roster}
        aria-label={t("web.people.membersView.orgMembers")}
        ref={roster}
      >
        {membersHeader}
        {filled(membersWaiting) && (
          <div className={styles.waiting}>{membersWaiting}</div>
        )}
        {availability === "stale" && (
          <div className={styles.rosterNotice}>
            <OfflineNotice onRetry={onRetry} />
          </div>
        )}
        <div className={styles.memberList}>
          {registry && (
            <SegmentedControl
              aria-label={t("web.people.membersView.orgMembers")}
              value="people"
              className={styles.switch}
              onValueChange={(value) => {
                if (value === "agents") follow(registry);
              }}
            >
              <SegmentedControlIndicator />
              <SegmentedControlItem value="people">
                {t("web.people.membersView.peopleCount", {
                  count: activePeopleCount ?? members.length,
                })}
              </SegmentedControlItem>
              <SegmentedControlItem value="agents">
                {activeAgentsCount === undefined
                  ? t("web.people.membersView.agents")
                  : t("web.people.membersView.agentsCount", {
                      count: activeAgentsCount,
                    })}
              </SegmentedControlItem>
            </SegmentedControl>
          )}
          {showTools && (
            <div className={styles.filters} data-phone={phone || undefined}>
              <SearchField
                data-section-search
                inputRef={search}
                data-member-search
                label={t("web.people.membersView.findAMemberByName")}
                placeholder={t("web.people.membersView.findByName")}
                value={query}
                onValueChange={(q) => {
                  onFiltersChange({ ...filters, q });
                }}
              />
              <FilterBar
                variant={phone ? "staged" : "inline"}
                fields={[
                  {
                    id: "role",
                    label: t("web.people.membersView.role"),
                    single: true,
                    options: roleChoices,
                  },
                  ...(former
                    ? [
                        {
                          id: "former",
                          label: t("web.people.membersView.show"),
                          single: true,
                          options: [
                            {
                              value: "former",
                              label: t("web.people.membersView.formerMembers"),
                            },
                          ],
                        },
                      ]
                    : []),
                ]}
                value={{
                  role: role ? [`role:${role}`] : [],
                  former: former ? ["former"] : [],
                }}
                onValueChange={(next) => {
                  setFindOpen(true);
                  const role = next.role?.[0]?.slice("role:".length);
                  const former =
                    !isHostRole(role) && Boolean(next.former?.length);
                  if (former !== filters.former)
                    updateDisplay({ facts: { former } });
                  onFiltersChange({ ...filters, role, former });
                }}
              />
            </div>
          )}
          {availability === "loading" ? (
            <RosterLoading phone={phone} />
          ) : availability === "failed" ? (
            <PageListState
              pose="error"
              title={t("web.people.membersView.membersCouldntLoad")}
              line={t("web.people.membersView.tryAgainToSeeThe")}
              action={{
                label: t("web.people.membersView.tryAgain"),
                onClick: () => {
                  search.current?.focus();
                  if (onRetry) onRetry();
                  else window.location.reload();
                },
              }}
            />
          ) : (
            <>
              {members.length ? (
                <MemberRoster
                  members={members}
                  namespace={namespace.slug}
                  viewerId={viewerId}
                  roles={roles}
                  selectedMemberId={selectedMemberId}
                  selectedUsername={selectedUsername}
                  phone={phone}
                  navigation={{ ...navigation, webBase: webBase ?? frameBase }}
                  memberRowEnd={memberRowEnd}
                  work={Boolean(choice.facts.work)}
                  columns={shownColumns}
                />
              ) : page.number > 1 ? (
                <p className={styles.muted} role="status">
                  {t("web.people.membersView.noMembersOnThisPage")}
                </p>
              ) : (
                <NoListMatches
                  message={t("web.people.membersView.noMatch")}
                  onClear={() => {
                    openFind();
                    onFiltersChange({ former, sort });
                  }}
                />
              )}
              {"total" in page && members.length && showRange ? (
                <Pagination
                  className={styles.pagination}
                  aria-label={t("web.people.membersView.membersPages")}
                  page={page.number}
                  total={page.total}
                  pageSize={page.size}
                  rangeTypography="body"
                  labels={labels}
                  onPageChange={onPageChange}
                />
              ) : (
                paginated && (
                  <Pagination
                    className={styles.pagination}
                    aria-label={t("web.people.membersView.membersPages")}
                    page={page.number}
                    pageCount={page.number + Number(hasNext)}
                    labels={labels}
                    onPageChange={onPageChange}
                  >
                    {({ page }) => (
                      <PaginationList className={styles.pageSteps}>
                        <PaginationItem>
                          <PaginationPrevious
                            label={labels.previous}
                            aria-label={labels.previousPage}
                          />
                        </PaginationItem>
                        <li className={styles.pageCount} aria-live="polite">
                          {t("web.people.membersView.page", { page })}
                        </li>
                        <PaginationItem>
                          <PaginationNext
                            label={labels.next}
                            aria-label={labels.nextPage}
                          />
                        </PaginationItem>
                      </PaginationList>
                    )}
                  </Pagination>
                )
              )}
            </>
          )}
        </div>
        {membersFooter}
      </section>
      {phone && membersAction && (
        <PhoneWorkspaceFooter>
          <div className={styles.phoneAction}>{membersAction}</div>
        </PhoneWorkspaceFooter>
      )}
      {phone && <DisplayMenu {...display} />}
      <SidePanel
        variant="overlay"
        open={Boolean(children)}
        label={t("web.people.membersView.memberRecord")}
        className={styles.recordPanel}
        returnFocus={returnFocus}
        onOpenChangeComplete={(open) => {
          if (!open) {
            const target = returnFocus.current;
            if (target?.isConnected) target.focus({ preventScroll: true });
            // A record opened by its address has no row to return to here;
            // the page may already have focused the person's row.
            else if (!roster.current?.contains(document.activeElement))
              (search.current ?? searchButton.current ?? more.current)?.focus();
          }
        }}
        onOpenChange={(open) => {
          if (!open && back) follow(back);
        }}
      >
        {children}
      </SidePanel>
    </div>,
    headActions,
  );
}
