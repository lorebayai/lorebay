"use client";

import {
  Pagination,
  PaginationItem,
  PaginationList,
  PaginationNext,
  PaginationPrevious,
  type PaginationLabels,
} from "@lorebay/ui/pagination";
import { SearchField } from "@lorebay/ui/search-field";
import { useContext, type ReactNode } from "react";
import { coreRoles, type HostRole } from "../../../host";
import { FrameWebBase } from "../../../shell/app-frame";
import { Choice } from "../../../shell/dialog-parts";
import { NoListMatches, OfflineNotice } from "../../../shell/state-view";
import { MemberRoster } from "./member-roster";
import {
  formatCount,
  peopleText,
  type MemberRecord,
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
  offline?: boolean;
  onRetry?: () => void;
  membersHeader?: ReactNode;
  memberRowEnd?: Readonly<Record<string, ReactNode>>;
  membersFooter?: ReactNode;
}

const paginationLabels: PaginationLabels = {
  previous: "Previous",
  previousPage: "Previous page of members",
  next: "Next",
  nextPage: "Next page of members",
  page: (page) => `Members page ${page}`,
  range: (range, total) => (
    <>
      {range} of {total} members
    </>
  ),
};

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
  offline,
  onRetry,
  membersHeader,
  memberRowEnd,
  membersFooter,
  webBase,
  ...navigation
}: MembersViewProps) {
  const frameBase = useContext(FrameWebBase);
  const query = filters.q ?? "";
  const role = filters.role;
  const currentRole =
    role && !roles.some(({ id }) => id === role)
      ? {
          value: `role:${role}`,
          label:
            coreRoles.find(({ id }) => id === role)?.label ?? "Current role",
        }
      : undefined;
  const former = filters.former ?? false;
  const hasNext =
    "hasNext" in page ? page.hasNext : page.number * page.size < page.total;
  const sliceEmpty =
    page.number > 1 || ("hasNext" in page ? hasNext : page.total > 0);

  if (phone && children) return children;
  return (
    <div className={styles.content} data-pane={children ? true : undefined}>
      <section className={styles.roster} aria-label="Org members">
        {membersHeader}
        {offline && <OfflineNotice onRetry={onRetry} />}
        <div className={styles.filters}>
          <SearchField
            label="Find a member by name"
            placeholder="Find by name"
            value={query}
            onValueChange={(q) => {
              onFiltersChange({ ...filters, q });
            }}
          />
          <div className={styles.choice}>
            <Choice
              label="Filter by role"
              value={role ? `role:${role}` : "all"}
              choices={[
                { value: "all", label: "All roles" },
                ...roles.map(({ id, label }) => ({
                  value: `role:${id}`,
                  label: peopleText(label),
                })),
                ...(currentRole ? [currentRole] : []),
              ]}
              onChange={(value) => {
                onFiltersChange({
                  ...filters,
                  role:
                    value === "all" ? undefined : value.slice("role:".length),
                });
              }}
              phone={phone}
            />
          </div>
          <div className={styles.choice}>
            <Choice
              label="Membership"
              value={former ? "former" : "current"}
              choices={[
                { value: "current", label: "Current members" },
                { value: "former", label: "Former members" },
              ]}
              onChange={(value) => {
                onFiltersChange({ ...filters, former: value === "former" });
              }}
              phone={phone}
            />
          </div>
        </div>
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
        ) : sliceEmpty ? (
          <p className={styles.muted} role="status">
            No members on this page
          </p>
        ) : query || role ? (
          <NoListMatches
            onClear={() => {
              onFiltersChange({ former });
            }}
          />
        ) : (
          <p className={styles.muted} role="status">
            {former ? "No former members" : "No members"}
          </p>
        )}
        {"total" in page && members.length ? (
          <Pagination
            className={styles.pagination}
            aria-label="Members pages"
            page={page.number}
            total={page.total}
            pageSize={page.size}
            labels={paginationLabels}
            onPageChange={onPageChange}
          />
        ) : (
          (page.number > 1 || hasNext) && (
            <Pagination
              className={styles.pagination}
              aria-label="Members pages"
              page={page.number}
              pageCount={page.number + Number(hasNext)}
              labels={paginationLabels}
              onPageChange={onPageChange}
            >
              {({ page }) => (
                <PaginationList className={styles.pageSteps}>
                  <PaginationItem>
                    <PaginationPrevious
                      label={paginationLabels.previous}
                      aria-label={paginationLabels.previousPage}
                    />
                  </PaginationItem>
                  <li className={styles.pageCount} aria-live="polite">
                    Page {formatCount.format(page)}
                  </li>
                  <PaginationItem>
                    <PaginationNext
                      label={paginationLabels.next}
                      aria-label={paginationLabels.nextPage}
                    />
                  </PaginationItem>
                </PaginationList>
              )}
            </Pagination>
          )
        )}
        {membersFooter}
      </section>
      {children}
    </div>
  );
}
