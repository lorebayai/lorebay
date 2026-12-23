"use client";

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
import { useContext, useLayoutEffect, useRef, type ReactNode } from "react";
import { useTranslations } from "#translator";
import { coreRoleList } from "../../../core-roles";
import { releasedRoles, type HostRole } from "../../../host";
import { FrameWebBase } from "../../../shell/app-frame";
import { Choice } from "../../../shell/dialog-parts";
import {
  NoListMatches,
  OfflineNotice,
  PageListState,
} from "../../../shell/state-view";
import { MemberRoster } from "./member-roster";
import {
  formatCount,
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
  selectedUsername?: string;
  /** The selected record, when this list and the record share a layout. */
  children?: ReactNode;
  availability?: MembersAvailability;
  onRetry?: () => void;
  membersHeader?: ReactNode;
  memberRowEnd?: Readonly<Record<string, ReactNode>>;
  membersFooter?: ReactNode;
}

const paginationLabels = (noun: "members" | "people"): PaginationLabels => ({
  previous: "Previous",
  previousPage: "Previous page of members",
  next: "Next",
  nextPage: "Next page of members",
  page: (page) => `Members page ${page}`,
  range: (range, total) => (
    <>
      {range} of {total} {noun}
    </>
  ),
});

export function RosterLoading({ phone = false }: { phone?: boolean }) {
  return (
    <div role="status">
      <Delayed>
        <VisuallyHidden>Loading members…</VisuallyHidden>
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
                {!phone && <Skeleton className={styles.loadingRole} />}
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
  selectedUsername,
  children,
  availability = "ready",
  onRetry,
  membersHeader,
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
  const previousSelection = useRef(selectedUsername);
  const focusRecord = useRef(false);
  const query = filters.q ?? "";
  const role = filters.role;
  const availableRoles = releasedRoles(roles, navigation.released);
  const currentRole =
    role && !availableRoles.some(({ id }) => id === role)
      ? {
          value: `role:${role}`,
          label: peopleText(
            roles.find(({ id }) => id === role)?.label ??
              coreRoleList(t).find(({ id }) => id === role)?.label ??
              "Current role",
          ),
        }
      : undefined;
  const roleChoices = [
    ...availableRoles.map(({ id, label }) => ({
      value: `role:${id}`,
      label: peopleText(label),
    })),
    ...(currentRole ? [currentRole] : []),
  ];
  const former = filters.former ?? false;
  const labels = paginationLabels(former ? "people" : "members");
  const hasNext =
    "hasNext" in page ? page.hasNext : page.number * page.size < page.total;

  useLayoutEffect(() => {
    const previous = previousSelection.current;
    if (previous !== selectedUsername) {
      previousSelection.current = selectedUsername;
      focusRecord.current = !previous && Boolean(selectedUsername);
      if (previous && !selectedUsername) {
        const row = roster.current?.querySelector<HTMLAnchorElement>(
          `[data-member="${CSS.escape(previous)}"]`,
        );
        (row ?? search.current)?.focus();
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

  if (phone && children)
    return (
      <div className={styles.content} ref={content}>
        {children}
      </div>
    );
  return (
    <div
      className={styles.content}
      data-pane={children ? true : undefined}
      ref={content}
    >
      {availability !== "stale" && <FrameOfflineNotice />}
      <section className={styles.roster} aria-label="Org members" ref={roster}>
        {membersHeader}
        {availability === "stale" && (
          <div className={styles.rosterNotice}>
            <OfflineNotice onRetry={onRetry} />
          </div>
        )}
        <div className={styles.memberList}>
          <div className={styles.filters} data-phone={phone || undefined}>
            <SearchField
              inputRef={search}
              label="Find a member by name"
              placeholder="Find by name"
              value={query}
              onValueChange={(q) => {
                onFiltersChange({ ...filters, q });
              }}
            />
            {phone ? (
              <FilterBar
                variant="staged"
                fields={[
                  {
                    id: "role",
                    label: "Role",
                    single: true,
                    options: roleChoices,
                  },
                  {
                    id: "former",
                    label: "Show",
                    single: true,
                    options: [{ value: "former", label: "Former members" }],
                  },
                ]}
                value={{
                  role: role ? [`role:${role}`] : [],
                  former: former ? ["former"] : [],
                }}
                onValueChange={(next) => {
                  onFiltersChange({
                    ...filters,
                    role: next.role?.[0]?.slice("role:".length),
                    former: Boolean(next.former?.length),
                  });
                }}
              />
            ) : (
              <>
                <div className={styles.choice}>
                  <Choice
                    label="Filter by role"
                    value={role ? `role:${role}` : "all"}
                    choices={[
                      { value: "all", label: "All roles" },
                      ...roleChoices,
                    ]}
                    onChange={(value) => {
                      onFiltersChange({
                        ...filters,
                        role:
                          value === "all"
                            ? undefined
                            : value.slice("role:".length),
                      });
                    }}
                  />
                </div>
                <div className={styles.choice}>
                  <Choice
                    label="Membership"
                    value={former ? "former" : "current"}
                    choices={[
                      { value: "current", label: "Current members" },
                      { value: "former", label: "Current and former" },
                    ]}
                    onChange={(value) => {
                      onFiltersChange({
                        ...filters,
                        former: value === "former",
                      });
                    }}
                  />
                </div>
              </>
            )}
          </div>
          {availability === "loading" ? (
            <RosterLoading phone={phone} />
          ) : availability === "failed" ? (
            <PageListState
              pose="error"
              title="Members couldn’t load"
              line="Try again to see the org’s people."
              action={{
                label: "Try again",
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
                  selectedUsername={selectedUsername}
                  phone={phone}
                  navigation={{ ...navigation, webBase: webBase ?? frameBase }}
                  memberRowEnd={memberRowEnd}
                />
              ) : page.number > 1 ? (
                <p className={styles.muted} role="status">
                  No members on this page
                </p>
              ) : (
                <NoListMatches
                  message="No match"
                  onClear={() => {
                    search.current?.focus();
                    onFiltersChange({ former });
                  }}
                />
              )}
              {"total" in page && members.length ? (
                <Pagination
                  className={styles.pagination}
                  aria-label="Members pages"
                  page={page.number}
                  total={page.total}
                  pageSize={page.size}
                  rangeTypography="body"
                  labels={labels}
                  onPageChange={onPageChange}
                />
              ) : (
                (page.number > 1 || hasNext) && (
                  <Pagination
                    className={styles.pagination}
                    aria-label="Members pages"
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
                          Page {formatCount.format(page)}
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
      {children}
    </div>
  );
}
