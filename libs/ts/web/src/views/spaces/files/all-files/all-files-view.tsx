"use client";

import { isReleased } from "../../../../release";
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
import { Card, CardTitle } from "@lorebay/ui/card";
import { Button } from "@lorebay/ui/button";
import {
  FileListRow,
  FileStatus,
  type FileListRowProps,
} from "@lorebay/ui/file-list-row";
import { FileThumbnail } from "@lorebay/ui/file-thumbnail";
import {
  FilterBar,
  type FilterField,
  type FilterSelections,
} from "@lorebay/ui/filter-bar";
import { IconButton } from "@lorebay/ui/icon-button";
import { Icon } from "@lorebay/ui/icon";
import { Link } from "@lorebay/ui/link";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import { ChevronRight, Ellipsis, Link as LinkIcon } from "lucide-react";
import { PageHeader } from "@lorebay/ui/page-header";
import { SearchField } from "@lorebay/ui/search-field";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "@lorebay/ui/segmented-control";
import { SortControl } from "@lorebay/ui/sort-control";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@lorebay/ui/table";
import { Tabs, TabsList, TabsTab } from "@lorebay/ui/tabs";
import { useContext, useId, useRef, useState, type ReactNode } from "react";
import css from "./all-files-view.module.css";

type Group = {
  id: string;
  title: string;
  byline?: ReactNode;
  summary: string;
  rows: readonly FileListRowProps[];
  more?: { label: string; show: () => void };
};
export type LibraryViewChoice = "list" | "grid" | "table";

type LibraryDisplay = {
  /** The current person's library choice in this namespace. */
  viewChoice?: LibraryViewChoice;
  onViewChoice?: (
    view: LibraryViewChoice,
    target: { namespace: string },
  ) => void;
};

export type AllFilesViewProps = SceneNavigation &
  LibraryDisplay & {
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
const views = [
  ["list", "List"],
  ["grid", "Grid"],
  ["table", "Table"],
] as const;

export function useLibraryViewChoice(
  namespace: string,
  { viewChoice, onViewChoice }: LibraryDisplay = {},
) {
  const [local, setLocal] = useState<{
    namespace: string;
    view: LibraryViewChoice;
  }>({
    namespace,
    view: "list",
  });
  if (local.namespace !== namespace) setLocal({ namespace, view: "list" });
  const view =
    viewChoice ?? (local.namespace === namespace ? local.view : "list");
  return {
    viewChoice: view,
    selectView:
      viewChoice !== undefined && !onViewChoice
        ? undefined
        : (next: LibraryViewChoice) => {
            if (next === view) return;
            if (viewChoice === undefined) setLocal({ namespace, view: next });
            onViewChoice?.(next, { namespace });
          },
  };
}

function FilePresentation({
  file,
  grid,
}: {
  file: FileListRowProps;
  grid: boolean;
}) {
  const menu = useRef<HTMLButtonElement>(null);
  const { action, secondaryLink } = file;
  const thumbnail = (
    <FileThumbnail
      preview={{ kind: "cover", file: file.cover }}
      fit={grid ? "wide" : undefined}
    />
  );
  const open = (
    <button
      type="button"
      className={css.openFile}
      data-open-file={file.id}
      aria-keyshortcuts={action ? "Shift+F10" : undefined}
      onClick={file.onOpen}
      onKeyDown={(event) => {
        if (
          action &&
          (event.key === "ContextMenu" ||
            (event.shiftKey && event.key === "F10"))
        ) {
          event.preventDefault();
          menu.current?.click();
        }
      }}
    >
      {grid ? (
        <span className={css.gridThumbnail}>{thumbnail}</span>
      ) : (
        thumbnail
      )}
      <strong>{file.title}</strong>
    </button>
  );
  const status = (file.reviewAge || file.mark) && (
    <div className={css.fileStatus}>
      {file.mark && <FileStatus warning={file.warning}>{file.mark}</FileStatus>}
      {file.reviewAge && <small>{file.reviewAge}</small>}
    </div>
  );
  const actions = (action || secondaryLink) && (
    <div className={css.fileActions}>
      {secondaryLink && (
        <Button
          variant="ghost"
          size="sm"
          trailingIcon={ChevronRight}
          render={<a href={secondaryLink.href} />}
        >
          {secondaryLink.label}
        </Button>
      )}
      {action && (
        <Menu presentation="popover">
          <MenuTrigger
            render={
              <IconButton
                icon={Ellipsis}
                label={`More actions for ${file.title}`}
                ref={menu}
              />
            }
          />
          <MenuContent align="end" variant="compact">
            <MenuItem onSelect={action.onSelect}>
              <Icon icon={action.icon} /> {action.label}
            </MenuItem>
          </MenuContent>
        </Menu>
      )}
    </div>
  );
  return grid ? (
    <li data-file={file.id}>
      <Card className={css.fileCard}>
        {open}
        <div className={css.fileDetails}>{file.description}</div>
        {status}
        {actions}
      </Card>
    </li>
  ) : (
    <TableRow data-file={file.id}>
      <TableCell>{open}</TableCell>
      <TableCell>{file.description}</TableCell>
      <TableCell>{status}</TableCell>
      <TableCell>{actions}</TableCell>
    </TableRow>
  );
}

function FileGroup({
  title,
  rows,
  view,
}: {
  title: string;
  rows: readonly FileListRowProps[];
  view: "grid" | "table";
}) {
  if (!rows.length) return null;
  return (
    <li>
      {view === "grid" ? (
        <ul className={css.grid} role="list" aria-label={title}>
          {rows.map((file) => (
            <FilePresentation key={file.id} file={file} grid />
          ))}
        </ul>
      ) : (
        <Table aria-label={title}>
          <TableHeader>
            <TableRow>
              <TableHead>File</TableHead>
              <TableHead>Details</TableHead>
              <TableHead>Review</TableHead>
              <TableHead>Actions</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {rows.map((file) => (
              <FilePresentation key={file.id} file={file} grid={false} />
            ))}
          </TableBody>
        </Table>
      )}
    </li>
  );
}

export function AllFilesView(props: AllFilesViewProps) {
  const frameBase = useContext(FrameWebBase);
  const webBase = props.webBase ?? frameBase;
  const searchable = isReleased("file_search", props.navigation.released);
  const libraryViews =
    !props.phone && isReleased("library_view", props.navigation.released);
  const display = useLibraryViewChoice(props.namespace, props);
  const view = libraryViews ? display.viewChoice : "list";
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
        {libraryViews && display.selectView && (
          <SegmentedControl
            aria-label="Library view"
            value={view}
            onValueChange={(value) => {
              const next = views.find(([choice]) => choice === value)?.[0];
              if (next) display.selectView?.(next);
            }}
          >
            {views.map(([value, label]) => (
              <SegmentedControlItem key={value} value={value}>
                {label}
              </SegmentedControlItem>
            ))}
          </SegmentedControl>
        )}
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
            ...(view === "list"
              ? group.rows.map((file) => (
                  <FileListRow
                    key={`file:${file.id}`}
                    {...admittedFile(file)}
                    phone={props.phone}
                  />
                ))
              : [
                  <FileGroup
                    key={`files:${group.id}`}
                    title={group.title}
                    rows={group.rows.map(admittedFile)}
                    view={view}
                  />,
                ]),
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
