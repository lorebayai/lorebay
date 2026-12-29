"use client";

import { useTranslations } from "#translator";
import { isReleased } from "../../../../capabilities";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  allowedRouteHref,
  followRouteLink,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import { filesAddress } from "../file-view/file-record";
import {
  NamedOrderMotion,
  useNamedOrderMotion,
} from "../../../../shell/list-motion";
import { NoListMatches } from "../../../../shell/state-view";
import { CardTitle } from "@lorebay/ui/card";
import { Button } from "@lorebay/ui/button";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { FileListRow, type FileListRowProps } from "@lorebay/ui/file-list-row";
import {
  FilterBar,
  type FilterField,
  type FilterSelections,
} from "@lorebay/ui/filter-bar";
import { IconButton } from "@lorebay/ui/icon-button";
import { Link } from "@lorebay/ui/link";
import { ArrowLeft, Link as LinkIcon } from "lucide-react";
import { PageHeader } from "@lorebay/ui/page-header";
import { FrameOfflineNotice } from "../../../../shell/frame-offline-notice";
import { SampleRows } from "@lorebay/ui/sample-rows";
import { SearchField } from "@lorebay/ui/search-field";
import { SortControl } from "@lorebay/ui/sort-control";
import { Tabs, TabsList, TabsTab } from "@lorebay/ui/tabs";
import { useContext, useId, type ReactNode } from "react";
import css from "./all-files-view.module.css";

type RowItem = FileListRowProps & {
  details?: { label: string; text: string };
};

type Group = {
  id: string;
  title: string;
  byline?: ReactNode;
  summary: string;
  rows: readonly RowItem[];
  more?: { label: string; show: () => void };
};
export type AllFilesViewProps = SceneNavigation & {
  phone: boolean;
  search: string;
  onSearch: (search: string) => void;
  filters: FilterSelections;
  onFilters: (filters: FilterSelections) => void;
  fields: readonly FilterField[];
  filterCount?: (filters: FilterSelections) => number;
  phoneFiltersOpen?: boolean;
  searchable?: boolean;
  presets?: readonly (readonly [value: string, label: string])[];
  preset: string;
  onPreset: (preset: string) => void;
  orders?: readonly { value: string; label: string }[];
  order: string;
  onOrder: (order: string) => void;
  resultCount: string;
  groups: readonly Group[];
  matches?: readonly { id: string; title: string; count: string }[];
  noMatchMessage?: string;
  onClear?: () => void;
  heading?: boolean;
  back?: { label: string; href: string };
  onNavigate?: (href: string) => void;
  spaceBanner?: ReactNode;
  searchInPage?: boolean;
  onCopy?: () => void;
  more?: { label: string; show: () => void };
};

const presetKeys = [
  ["all", "web.files.allFiles.presetAll"],
  ["to-review", "web.files.allFiles.presetToReview"],
  ["accepted", "web.files.allFiles.presetAccepted"],
  ["links", "web.files.allFiles.presetLinks"],
  ["evidence", "web.files.allFiles.presetEvidence"],
  ["drafts", "web.files.allFiles.presetDrafts"],
  ["mine", "web.files.allFiles.presetMine"],
] as const;
const orderKeys = [
  { value: "newest", key: "web.files.allFiles.orderNewest" },
  { value: "oldest", key: "web.files.allFiles.orderOldest" },
  { value: "goal", key: "web.files.allFiles.orderGoal" },
  { value: "largest", key: "web.files.allFiles.orderLargest" },
  { value: "most-versions", key: "web.files.allFiles.orderMostVersions" },
  { value: "az", key: "web.files.allFiles.orderAz" },
  { value: "match", key: "web.files.allFiles.orderMatch" },
] as const;
export function AllFilesView(props: AllFilesViewProps) {
  const t = useTranslations();
  const frameBase = useContext(FrameWebBase);
  const webBase = props.webBase ?? frameBase;
  const searchReleased = isReleased("file_search", props.navigation.released);
  const searchable = props.searchable ?? searchReleased;
  const hasFilters = Object.values(props.filters).some(
    (values) => values.length > 0,
  );
  const hasTools = Boolean(
    (searchable && !props.searchInPage) ||
    props.fields.length > 0 ||
    (props.phone && !props.heading && props.onCopy),
  );
  const isFiltered = Boolean(
    props.search || props.onClear || props.preset !== "all" || hasFilters,
  );
  const onNavigate = props.navigation.onNavigate ?? props.onNavigate;
  const id = useId();
  const {
    list: orderList,
    intent: orderIntent,
    select: selectOrder,
  } = useNamedOrderMotion(props.order);
  if (!filesAddress({ ...props, webBase }, "files"))
    return <AddressStateView state="unknown" phone={props.phone} />;
  const backHref = props.back
    ? allowedRouteHref(webBase, props.navigation, props.back.href, "files", {
        spaceId: props.spaceId,
      })
    : undefined;
  const visiblePresets =
    props.presets ?? presetKeys.map(([value, key]) => [value, t(key)] as const);
  const allOrders =
    props.orders ??
    orderKeys.map(({ value, key }) => ({ value, label: t(key) }));
  const visibleOrders = searchReleased
    ? allOrders
    : allOrders.filter(({ value }) => value !== "match");
  function admittedFile(file: FileListRowProps) {
    const link = file.secondaryLink;
    const href = allowedRouteHref(
      webBase,
      props.navigation,
      link?.href,
      undefined,
      { spaceId: props.spaceId },
    );
    return {
      ...file,
      secondaryLink: link && href ? { ...link, href } : undefined,
    };
  }
  const fields = (
    <FilterBar
      fields={props.fields}
      value={props.filters}
      onValueChange={props.onFilters}
    />
  );
  const library = (
    <div
      ref={orderList}
      className={css.library}
      data-phone={props.phone || undefined}
    >
      {backHref && props.back && (
        <div className={css.toolbar}>
          <Button
            className={css.back}
            size={props.phone ? "touch" : "lg"}
            variant="ghost"
            leadingIcon={ArrowLeft}
            render={
              <a
                href={backHref}
                onClick={(event) => {
                  followRouteLink(event, backHref, onNavigate);
                }}
              />
            }
          >
            {props.back.label}
          </Button>
        </div>
      )}
      {props.heading && (
        <PageHeader
          className={css.pageHeader}
          title={t("web.files.allFiles.title")}
          actions={
            props.onCopy && (
              <Button size="page-action" variant="ghost" onClick={props.onCopy}>
                {t("web.files.allFiles.copyLink")}
              </Button>
            )
          }
        />
      )}
      {props.spaceBanner}
      <FrameOfflineNotice />
      {hasTools && (
        <div className={css.tools}>
          {searchable && !props.searchInPage && (
            <SearchField
              data-section-search=""
              className={css.search}
              value={props.search}
              onValueChange={props.onSearch}
              placeholder={t("web.files.allFiles.searchPlaceholder")}
              label={t("web.files.allFiles.searchLabel")}
            />
          )}
          {props.fields.length > 0 &&
            (props.phone ? (
              <FilterBar
                variant="staged"
                defaultOpen={props.phoneFiltersOpen}
                fields={props.fields}
                value={props.filters}
                onValueChange={props.onFilters}
                getResultCount={props.filterCount}
                labels={{
                  results: (count) =>
                    t("web.files.allFiles.filterResultCount", { count }),
                }}
              />
            ) : (
              fields
            ))}
          {props.phone && !props.heading && props.onCopy && (
            <IconButton
              icon={LinkIcon}
              label={t("web.files.allFiles.copyLink")}
              onClick={props.onCopy}
            />
          )}
        </div>
      )}
      {visiblePresets.length > 1 && (
        <Tabs
          value={props.preset}
          onValueChange={(next) => {
            if (next != null) props.onPreset(next);
          }}
        >
          <TabsList aria-label={t("web.files.allFiles.tabsLabel")}>
            {visiblePresets.map(([value, label]) => (
              <TabsTab key={value} value={value}>
                {label}
              </TabsTab>
            ))}
          </TabsList>
        </Tabs>
      )}
      {(props.resultCount || visibleOrders.length > 1) && (
        <div className={css.status}>
          <span role="status">{props.resultCount}</span>
          {visibleOrders.length > 1 && (
            <SortControl
              label={t("web.files.allFiles.orderLabel")}
              options={visibleOrders}
              value={props.order}
              onValueChange={(order) => {
                selectOrder(order);
                props.onOrder(order);
              }}
            />
          )}
        </div>
      )}
      {searchReleased && props.matches?.length
        ? (() => {
            const matchList = (
              <ul className={css.matches}>
                {props.matches.map((match) => (
                  <li key={match.id}>
                    {props.groups.some((group) => group.id === match.id) ? (
                      <Link variant="ink" href={`#${id}-${match.id}`}>
                        {match.title}
                      </Link>
                    ) : (
                      <span>{match.title}</span>
                    )}
                    <span>{match.count}</span>
                  </li>
                ))}
              </ul>
            );
            return props.phone && props.matches.length > 1 ? (
              <Disclosure className={css.matchesDisclosure}>
                <DisclosureTrigger variant="inline">
                  {t("web.files.allFiles.tasksWithMatchesCount", {
                    count: props.matches.length,
                  })}
                </DisclosureTrigger>
                <DisclosurePanel>{matchList}</DisclosurePanel>
              </Disclosure>
            ) : (
              <section aria-label={t("web.files.allFiles.tasksWithMatches")}>
                <CardTitle>
                  {t("web.files.allFiles.tasksWithMatches")}
                </CardTitle>
                {matchList}
              </section>
            );
          })()
        : null}
      {props.groups.length === 0 &&
        (isFiltered ? (
          <NoListMatches
            message={props.noMatchMessage ?? t("web.files.allFiles.noMatch")}
            onClear={
              hasFilters && !props.search && props.preset === "all"
                ? undefined
                : props.onClear
            }
          />
        ) : (
          <SampleRows
            variant="files"
            labels={{
              filesNote: t("web.files.allFiles.emptyNote"),
            }}
          />
        ))}
      {props.groups.length > 0 && (
        <ul
          className={css.rows}
          role="list"
          data-list-keys="[data-file]"
          data-list-opener="[data-open-file]"
        >
          {props.groups.flatMap((group) => [
            <li
              className={css.groupHeading}
              id={`${id}-${group.id}`}
              key={`group:${group.id}`}
            >
              <div className={css.groupTitle}>
                <CardTitle>{group.title}</CardTitle>
                {group.byline}
              </div>
              {group.summary && (
                <span className={css.groupSummary}>{group.summary}</span>
              )}
            </li>,
            ...group.rows.flatMap(({ details, ...file }) => [
              <FileListRow
                key={`file:${file.id}`}
                {...admittedFile(file)}
                phone={props.phone}
              />,
              ...(details
                ? [
                    <li key={`details:${file.id}`} className={css.rowDetails}>
                      <Disclosure>
                        <DisclosureTrigger variant="inline">
                          {details.label}
                        </DisclosureTrigger>
                        <DisclosurePanel>
                          <p className={css.rowDetailsText}>{details.text}</p>
                        </DisclosurePanel>
                      </Disclosure>
                    </li>,
                  ]
                : []),
            ]),
            group.more && (
              <li key={`more:${group.id}`} className={css.groupMore}>
                <Button
                  variant="secondary"
                  size="page-action"
                  onClick={group.more.show}
                >
                  {group.more.label}
                </Button>
              </li>
            ),
          ])}
        </ul>
      )}
      {props.more && (
        <div className={css.more}>
          <Button
            variant="secondary"
            size="page-action"
            onClick={props.more.show}
          >
            {props.more.label}
          </Button>
        </div>
      )}
    </div>
  );
  return (
    <NamedOrderMotion
      list={orderList}
      intent={orderIntent}
      order={props.order}
      query={props.search}
      filters={props.filters}
      preset={props.preset}
      rowSelector="[data-file]"
    >
      {library}
    </NamedOrderMotion>
  );
}
