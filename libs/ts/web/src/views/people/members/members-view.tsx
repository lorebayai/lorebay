"use client";

import { Pagination, type PaginationLabels } from "@lorebay/ui/pagination";
import { SearchField } from "@lorebay/ui/search-field";
import { useState, type ReactNode } from "react";
import type { HostRole } from "../../../host";
import { Choice } from "../../../shell/dialog-parts";
import { NoListMatches, OfflineNotice } from "../../../shell/state-view";
import { MemberRoster } from "./member-roster";
import {
  matchingMembers,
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
  members: readonly MemberRecord[];
  phone?: boolean;
  filters?: MembersFilters;
  onFiltersChange?: (filters: MembersFilters) => void;
  selectedUsername?: string;
  /** The selected record, when this list and the record share a layout. */
  children?: ReactNode;
  offline?: boolean;
  onRetry?: () => void;
}

const pageSize = 8;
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

export function MembersView(props: MembersViewProps) {
  return <MembersList key={props.namespace.id} {...props} />;
}

function MembersList({
  namespace,
  viewerId,
  roles,
  members,
  phone = false,
  filters: suppliedFilters,
  onFiltersChange,
  selectedUsername,
  children,
  offline,
  onRetry,
  ...navigation
}: MembersViewProps) {
  const [localFilters, setLocalFilters] = useState<MembersFilters>({});
  const [pagination, setPagination] = useState({
    query: "",
    role: "",
    former: false,
    page: 1,
  });
  const rawFilters = suppliedFilters ?? localFilters;
  const filters = {
    q: rawFilters.q,
    role: roles.find(({ id }) => id === rawFilters.role)?.id,
    former: rawFilters.former,
  };
  const query = filters.q ?? "";
  const role = filters.role ?? "";
  const former = filters.former ?? false;
  const visible = matchingMembers(members, roles, viewerId, filters);
  const currentPage =
    pagination.query === query &&
    pagination.role === role &&
    pagination.former === former
      ? pagination.page
      : 1;
  const page = Math.min(
    currentPage,
    Math.max(1, Math.ceil(visible.length / pageSize)),
  );
  const pageMembers = visible.slice((page - 1) * pageSize, page * pageSize);

  function changeFilters(next: MembersFilters) {
    if (!suppliedFilters) setLocalFilters(next);
    onFiltersChange?.(next);
  }

  if (phone && children) return children;
  return (
    <div className={styles.content} data-pane={children ? true : undefined}>
      <section className={styles.roster} aria-label="Org members">
        {offline && <OfflineNotice onRetry={onRetry} />}
        <div className={styles.filters}>
          <SearchField
            label="Find a member by name"
            placeholder="Find by name"
            value={query}
            onValueChange={(q) => {
              changeFilters({ ...filters, q });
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
              ]}
              onChange={(value) => {
                changeFilters({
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
                changeFilters({ ...filters, former: value === "former" });
              }}
              phone={phone}
            />
          </div>
        </div>
        {pageMembers.length ? (
          <MemberRoster
            members={pageMembers}
            namespace={namespace.slug}
            viewerId={viewerId}
            roles={roles}
            selectedUsername={selectedUsername}
            phone={phone}
            navigation={navigation}
          />
        ) : query || role ? (
          <NoListMatches
            onClear={() => {
              changeFilters({ former });
            }}
          />
        ) : (
          <p className={styles.muted} role="status">
            {former ? "No former members" : "No members"}
          </p>
        )}
        {visible.length > 0 && (
          <Pagination
            className={styles.pagination}
            aria-label="Members pages"
            page={page}
            total={visible.length}
            pageSize={pageSize}
            labels={paginationLabels}
            onPageChange={(next) => {
              setPagination({ query, role, former, page: next });
            }}
          />
        )}
      </section>
      {children}
    </div>
  );
}
