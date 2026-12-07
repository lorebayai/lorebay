"use client";

import { isReleased } from "../../../../capabilities";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  allowedRouteHref,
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
import { FileListRow, type FileListRowProps } from "@lorebay/ui/file-list-row";
import {
  FilterBar,
  type FilterField,
  type FilterSelections,
} from "@lorebay/ui/filter-bar";
import { IconButton } from "@lorebay/ui/icon-button";
import { Link } from "@lorebay/ui/link";
import { Link as LinkIcon } from "lucide-react";
import { PageHeader } from "@lorebay/ui/page-header";
import { SearchField } from "@lorebay/ui/search-field";
import { SortControl } from "@lorebay/ui/sort-control";
import { Tabs, TabsList, TabsTab } from "@lorebay/ui/tabs";
import { useContext, useId, type ReactNode } from "react";
import css from "./all-files-view.module.css";

type Group = {
  id: string;
  title: string;
  byline?: ReactNode;
  summary: string;
  rows: readonly FileListRowProps[];
  more?: { label: string; show: () => void };
};
export type AllFilesViewProps = SceneNavigation & {
  phone: boolean;
  search: string;
  onSearch: (search: string) => void;
  filters: FilterSelections;
  onFilters: (filters: FilterSelections) => void;
  fields: readonly FilterField[];
  filterCount: (filters: FilterSelections) => number;
  phoneFiltersOpen?: boolean;
  preset: string;
  onPreset: (preset: string) => void;
  order: string;
  onOrder: (order: string) => void;
  resultCount: string;
  groups: readonly Group[];
  matches?: readonly { id: string; title: string; count: string }[];
  onClear: () => void;
  heading?: boolean;
  spaceBanner?: ReactNode;
  searchInPage?: boolean;
  onCopy?: () => void;
  more?: { label: string; show: () => void };
};

const presets = [
  ["all", "All"],
  ["to-review", "To review"],
  ["accepted", "Accepted"],
  ["links", "Links"],
  ["evidence", "Evidence"],
  ["drafts", "Drafts"],
  ["mine", "Mine"],
] as const;
const orders = [
  { value: "newest", label: "Newest" },
  { value: "oldest", label: "Oldest" },
  { value: "goal", label: "By goal" },
  { value: "largest", label: "Largest" },
  { value: "most-versions", label: "Most versions" },
  { value: "az", label: "A–Z" },
  { value: "match", label: "Best match" },
];
export function AllFilesView(props: AllFilesViewProps) {
  const frameBase = useContext(FrameWebBase);
  const webBase = props.webBase ?? frameBase;
  const searchable = isReleased("file_search", props.navigation.released);
  const id = useId();
  const {
    list: orderList,
    intent: orderIntent,
    select: selectOrder,
  } = useNamedOrderMotion(props.order);
  if (!filesAddress({ ...props, webBase }, "files"))
    return <AddressStateView state="unknown" phone={props.phone} />;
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
    <div ref={orderList} className={css.library}>
      {props.heading && (
        <PageHeader
          title="All files"
          actions={
            props.onCopy && (
              <Button size="page-action" variant="ghost" onClick={props.onCopy}>
                Copy link
              </Button>
            )
          }
        />
      )}
      {props.spaceBanner}
      <div className={css.tools}>
        {searchable && !props.searchInPage && (
          <SearchField
            data-section-search=""
            value={props.search}
            onValueChange={props.onSearch}
            placeholder="Search files"
            label="Search all files"
          />
        )}
        {props.phone && (
          <FilterBar
            variant="staged"
            triggerLabel=""
            defaultOpen={props.phoneFiltersOpen}
            fields={props.fields}
            value={props.filters}
            onValueChange={props.onFilters}
            getResultCount={props.filterCount}
            labels={{ results: (count) => `${String(count)} files` }}
          />
        )}
        {props.phone && !props.heading && props.onCopy && (
          <IconButton
            icon={LinkIcon}
            label="Copy link"
            onClick={props.onCopy}
          />
        )}
      </div>
      {!props.phone && fields}
      <Tabs
        value={props.preset}
        onValueChange={(next) => {
          if (next != null) props.onPreset(next);
        }}
      >
        <TabsList aria-label="File views">
          {presets.map(([value, label]) => (
            <TabsTab key={value} value={value}>
              {label}
            </TabsTab>
          ))}
        </TabsList>
      </Tabs>
      <div className={css.status}>
        <span role="status">{props.resultCount}</span>
        <SortControl
          label="Order files"
          options={
            searchable
              ? orders
              : orders.filter(({ value }) => value !== "match")
          }
          value={props.order}
          onValueChange={(order) => {
            selectOrder(order);
            props.onOrder(order);
          }}
        />
      </div>
      {searchable && props.matches?.length ? (
        <section aria-label="Tasks with matches">
          <CardTitle>Tasks with matches</CardTitle>
          <ul className={css.matches}>
            {props.matches.map((match) => (
              <li key={match.id}>
                <Link variant="ink" href={`#${id}-${match.id}`}>
                  {match.title}
                </Link>
                <span>{match.count}</span>
              </li>
            ))}
          </ul>
        </section>
      ) : null}
      {props.groups.length === 0 && (
        <NoListMatches message="No match" onClear={props.onClear} />
      )}
      {props.groups.length > 0 && (
        <ul className={css.rows} role="list">
          {props.groups.flatMap((group) => [
            <li
              className={css.groupHeading}
              id={`${id}-${group.id}`}
              key={`group:${group.id}`}
            >
              <CardTitle>{group.title}</CardTitle>
              {group.byline}
              <p>{group.summary}</p>
            </li>,
            ...group.rows.map((file) => (
              <FileListRow
                key={`file:${file.id}`}
                {...admittedFile(file)}
                phone={props.phone}
              />
            )),
            group.more && (
              <li key={`more:${group.id}`} className={css.groupMore}>
                <Button
                  variant="ghost"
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
        <Button size="page-action" onClick={props.more.show}>
          {props.more.label}
        </Button>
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
