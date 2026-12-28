"use client";

import type { Translate } from "@lorebay/ui/messages";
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
  memberRowEnd?: Readonly<Record<string, ReactNode>>;
  membersFooter?: ReactNode;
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
                <span className={styles.rowMeta}>
                  <Skeleton className={styles.loadingRole} />
                  {!phone && <Skeleton className={styles.loadingAgents} />}
                </span>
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
  const role = filters.role;
  const availableRoles = releasedRoles(roles, navigation.released);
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
  const hasNext =
    "hasNext" in page ? page.hasNext : page.number * page.size < page.total;

  useLayoutEffect(() => {
    const previous = previousSelection.current;
    if (
      previous.selection !== selection ||
      previous.attribute !== selectionAttribute
    ) {
      previousSelection.current = { selection, attribute: selectionAttribute };
      focusRecord.current = !previous.selection && Boolean(selection);
      if (previous.selection && !selection) {
        const row = roster.current?.querySelector<HTMLAnchorElement>(
          `[${previous.attribute}="${CSS.escape(previous.selection)}"]`,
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
      <section
        className={styles.roster}
        aria-label={t("web.people.membersView.orgMembers")}
        ref={roster}
      >
        {membersHeader}
        {availability === "stale" && (
          <div className={styles.rosterNotice}>
            <OfflineNotice onRetry={onRetry} />
          </div>
        )}
        <div className={styles.memberList}>
          <div className={styles.filters} data-phone={phone || undefined}>
            <SearchField
              data-section-search=""
              inputRef={search}
              data-member-search
              label={t("web.people.membersView.findAMemberByName")}
              placeholder={t("web.people.membersView.findByName")}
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
                    label: t("web.people.membersView.role"),
                    single: true,
                    options: roleChoices,
                  },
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
                    label={t("web.people.membersView.filterByRole")}
                    value={role ? `role:${role}` : "all"}
                    choices={[
                      {
                        value: "all",
                        label: t("web.people.membersView.allRoles"),
                      },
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
                    label={t("web.people.membersView.membership")}
                    value={former ? "former" : "current"}
                    choices={[
                      {
                        value: "current",
                        label: t("web.people.membersView.currentMembers"),
                      },
                      {
                        value: "former",
                        label: t("web.people.membersView.currentAndFormer"),
                      },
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
                />
              ) : page.number > 1 ? (
                <p className={styles.muted} role="status">
                  {t("web.people.membersView.noMembersOnThisPage")}
                </p>
              ) : (
                <NoListMatches
                  message={t("web.people.membersView.noMatch")}
                  onClear={() => {
                    search.current?.focus();
                    onFiltersChange({ former });
                  }}
                />
              )}
              {"total" in page && members.length ? (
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
                (page.number > 1 || hasNext) && (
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
      {children}
    </div>
  );
}
