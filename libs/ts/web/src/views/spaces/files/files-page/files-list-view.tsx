"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { DisplayMenu, type DisplayMenuProps } from "@lorebay/ui/display-menu";
import { EmptyState } from "@lorebay/ui/empty-state";
import {
  FileThumbnail,
  type FileCoverPreview,
} from "@lorebay/ui/file-thumbnail";
import { FoldRow } from "@lorebay/ui/fold-row";
import { IconButton } from "@lorebay/ui/icon-button";
import {
  Menu,
  MenuContent,
  MenuRadioGroup,
  MenuRadioItem,
  MenuTrigger,
} from "@lorebay/ui/menu";
import { Pinned, type PinnedRecord } from "@lorebay/ui/pinned";
import { SearchField } from "@lorebay/ui/search-field";
import { Skeleton } from "@lorebay/ui/skeleton";
import { Tag } from "@lorebay/ui/tag";
import {
  ChevronDown,
  ChevronUp,
  ListFilter,
  Search,
  SlidersHorizontal,
  X,
} from "lucide-react";
import {
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import { FrameOfflineNotice } from "../../../../shell/frame-offline-notice";
import { filesTitle } from "./files-loading";
import css from "./files-list-view.module.css";

export type FilesListItem = {
  readonly id: string;
  readonly title: string;
  readonly age: string;
  readonly toReview?: boolean;
  readonly warnings: readonly string[];
  readonly facts: readonly string[];
  readonly cover: FileCoverPreview;
  readonly onOpen?: () => void;
};

export type FilesHitItem = {
  readonly id: string;
  readonly title: string;
  readonly version?: number;
  readonly place: string;
  readonly snippet: string;
  readonly searchedLabel?: string;
  readonly warnings: readonly string[];
  readonly cover: FileCoverPreview;
  readonly onOpen?: () => void;
};

export type FilesHitGroup = {
  readonly taskId: string;
  readonly key: string;
  readonly title: string;
  readonly files: readonly FilesHitItem[];
};

export type FilesTaskChoice = {
  readonly value: string;
  readonly label: string;
};

export type ActiveFilterChip = {
  readonly id: "task" | "name";
  readonly label: string;
  readonly onRemove: () => void;
};

export type FilesListViewProps = {
  spaceId: string;
  phone: boolean;
  loading?: boolean;
  mode: "grid" | "list";
  items?: readonly FilesListItem[];
  hitGroups?: readonly FilesHitGroup[];
  matchCounts?: readonly {
    readonly taskId: string;
    readonly key: string;
    readonly count: number;
  }[];
  activeTask?: string;
  activeFilters?: readonly ActiveFilterChip[];
  taskChoices?: readonly FilesTaskChoice[];
  onSelectTask?: (taskId: string | undefined) => void;
  searchValue: string;
  searchOpenByDefault: boolean;
  showSearchControl: boolean;
  showFilterControl: boolean;
  onSearchChange: (value: string) => void;
  onSearchSubmit?: () => void;
  onSearchFocusChange?: (focused: boolean) => void;
  onToggleTask?: (taskId: string) => void;
  display?: Omit<DisplayMenuProps, "presentation">;
  pinned?: {
    records: readonly PinnedRecord[];
    failed?: boolean;
    onRetry: () => void;
  };
  notice?: {
    readonly text: string;
    readonly actionLabel?: string;
    readonly onAction?: () => void;
  };
  paging?: {
    rangeLabel?: string;
    canPrev?: boolean;
    canNext?: boolean;
    nextLabel?: string;
    onPrev?: () => void;
    onNext?: () => void;
  };
  empty?: {
    kind: "space" | "query" | "filter" | "error" | "page-empty";
    query?: string;
    actionLabel?: string;
    actionHref?: string;
    onAction?: () => void;
    copyPrompt?: () => void;
    promptCopied?: boolean;
  };
};

function StatusMarks({
  toReview,
  warnings,
}: {
  toReview?: boolean;
  warnings: readonly string[];
}) {
  const t = useTranslations();
  return (
    <>
      {toReview && (
        <span className={css.statusLine} data-tone="to-review">
          <span className={css.dot} aria-hidden="true" />
          {t("web.files.filesPage.toReview")}
        </span>
      )}
      {warnings.map((warning) => (
        <span key={warning} className={css.statusLine} data-tone="warning">
          <span className={css.dot} data-tone="warning" aria-hidden="true" />
          {warning}
        </span>
      ))}
    </>
  );
}

function ItemShell({
  className,
  onOpen,
  children,
}: {
  className?: string;
  onOpen?: () => void;
  children: ReactNode;
}) {
  return onOpen ? (
    <button
      type="button"
      className={className}
      data-open-file=""
      onClick={onOpen}
    >
      {children}
    </button>
  ) : (
    <div className={className}>{children}</div>
  );
}

function DisplayControl({
  display,
  phone,
}: {
  display: Omit<DisplayMenuProps, "presentation">;
  phone: boolean;
}) {
  const t = useTranslations();
  const [open, setOpen] = useState(false);
  const triggerRef = useRef<HTMLButtonElement>(null);
  if (!phone) return <DisplayMenu {...display} presentation="popover" />;
  return (
    <>
      <Button
        ref={triggerRef}
        variant={display.changed ? "secondary" : "ghost"}
        size="sm"
        leadingIcon={SlidersHorizontal}
        onClick={() => {
          setOpen(true);
        }}
      >
        {t("web.files.filesPage.display")}
      </Button>
      <DisplayMenu
        {...display}
        presentation="sheet"
        open={open}
        onOpenChange={setOpen}
        finalFocus={() => triggerRef.current}
      />
    </>
  );
}

function TaskFilterMenu({
  choices,
  activeTask,
  onSelect,
  phone,
}: {
  choices: readonly FilesTaskChoice[];
  activeTask?: string;
  onSelect: (taskId: string | undefined) => void;
  phone: boolean;
}) {
  const t = useTranslations();
  if (choices.length === 0 && !activeTask) return null;
  return (
    <Menu presentation={phone ? "sheet" : "popover"}>
      <MenuTrigger
        render={
          <Button variant="secondary" size="sm" leadingIcon={ListFilter}>
            {t("web.files.filesPage.filter")}
          </Button>
        }
      />
      <MenuContent align="end">
        <MenuRadioGroup
          value={activeTask ?? ""}
          onValueChange={(value) => {
            onSelect(value || undefined);
          }}
        >
          <MenuRadioItem value="">
            {t("web.files.filesClient.presetAll")}
          </MenuRadioItem>
          {choices.map((choice) => (
            <MenuRadioItem key={choice.value} value={choice.value}>
              {choice.label}
            </MenuRadioItem>
          ))}
        </MenuRadioGroup>
      </MenuContent>
    </Menu>
  );
}

function useWideGrid(): boolean {
  return useSyncExternalStore(
    (onStoreChange) => {
      if (typeof window === "undefined") return () => {};
      const query = window.matchMedia("(min-width: 1500px)");
      query.addEventListener("change", onStoreChange);
      return () => {
        query.removeEventListener("change", onStoreChange);
      };
    },
    () =>
      typeof window !== "undefined" &&
      window.matchMedia("(min-width: 1500px)").matches,
    () => false,
  );
}

function MatchCountStrip({
  counts,
  phone,
  activeTask,
  onToggleTask,
}: {
  counts: NonNullable<FilesListViewProps["matchCounts"]>;
  phone: boolean;
  activeTask?: string;
  onToggleTask?: (taskId: string) => void;
}) {
  const t = useTranslations();
  if (counts.length === 0) return null;
  const chips = counts.map((entry) => {
    const active = activeTask === entry.taskId;
    return (
      <Button
        key={entry.taskId}
        variant={active ? "secondary" : "ghost"}
        size="sm"
        aria-pressed={active}
        onClick={() => {
          onToggleTask?.(entry.taskId);
        }}
      >
        {t("web.files.filesPage.taskMatchChip", {
          key: entry.key,
          count: entry.count,
        })}
      </Button>
    );
  });
  if (phone && counts.length > 2) {
    return (
      <FoldRow
        label={t("web.files.filesPage.tasksWithMatchesCount", {
          count: counts.length,
        })}
      >
        <div className={css.taskStrip}>{chips}</div>
      </FoldRow>
    );
  }
  return (
    <div
      className={css.taskStrip}
      aria-label={t("web.files.filesPage.tasksWithMatches")}
    >
      <span className={css.taskStripLabel}>
        {t("web.files.filesPage.tasksWithMatches")}
      </span>
      {chips}
    </div>
  );
}

/** Unified Files list: grid or list rows, search hits, pins disclosure, and centered states. */
export function FilesListView(props: FilesListViewProps) {
  const t = useTranslations();
  const title = filesTitle(t);
  const [searchOpened, setSearchOpened] = useState(false);
  const [expandedHit, setExpandedHit] = useState<string | undefined>();
  const wideGrid = useWideGrid();
  const inputRef = useRef<HTMLInputElement>(null);
  const searchIconRef = useRef<HTMLButtonElement>(null);
  const restoreIconFocus = useRef(false);

  const searchExpanded =
    props.showSearchControl &&
    (props.searchOpenByDefault || searchOpened || props.searchValue.length > 0);

  useEffect(() => {
    if (searchOpened) inputRef.current?.focus();
    else if (restoreIconFocus.current) {
      restoreIconFocus.current = false;
      searchIconRef.current?.focus();
    }
  }, [searchOpened, searchExpanded]);

  const hideHeading =
    props.empty?.kind === "space" ||
    (props.empty?.kind === "error" &&
      !props.searchValue &&
      !(props.activeFilters && props.activeFilters.length > 0));
  const showPinned = Boolean(
    props.pinned &&
    (props.pinned.records.length > 0 || props.pinned.failed) &&
    props.empty?.kind !== "space",
  );
  const items = props.items ?? [];
  const hitGroups = props.hitGroups ?? [];
  const activeFilters = props.activeFilters ?? [];

  function closeSearch() {
    restoreIconFocus.current = true;
    setSearchOpened(false);
    props.onSearchChange("");
  }

  const filterAndDisplay = (
    <>
      {props.showFilterControl && props.taskChoices && props.onSelectTask && (
        <TaskFilterMenu
          choices={props.taskChoices}
          activeTask={props.activeTask}
          onSelect={props.onSelectTask}
          phone={props.phone}
        />
      )}
      {props.display && (
        <DisplayControl display={props.display} phone={props.phone} />
      )}
    </>
  );

  return (
    <div className={css.page}>
      {!hideHeading && (!props.phone || !searchExpanded) && (
        <div className={css.topBar}>
          {!props.phone && <h1 className={css.title}>{title}</h1>}
          {!searchExpanded && (
            <div className={css.controls}>
              {props.showSearchControl && (
                <IconButton
                  ref={searchIconRef}
                  icon={Search}
                  data-section-search=""
                  label={t("web.files.filesPage.searchFiles")}
                  onClick={() => {
                    setSearchOpened(true);
                  }}
                />
              )}
              {filterAndDisplay}
            </div>
          )}
        </div>
      )}

      {!hideHeading && searchExpanded && (
        <div className={css.toolbar}>
          <form
            className={css.searchWrap}
            data-section-search=""
            onFocus={() => {
              props.onSearchFocusChange?.(true);
            }}
            onBlur={(event) => {
              if (!event.currentTarget.contains(event.relatedTarget)) {
                props.onSearchFocusChange?.(false);
              }
            }}
            onKeyDown={(event) => {
              if (
                event.key === "Escape" &&
                !props.searchOpenByDefault &&
                !props.searchValue
              ) {
                event.preventDefault();
                closeSearch();
              }
            }}
            onSubmit={(event) => {
              event.preventDefault();
              props.onSearchSubmit?.();
            }}
          >
            <SearchField
              inputRef={inputRef}
              variant={props.phone ? "phone" : "list"}
              label={t("web.files.filesPage.searchFiles")}
              placeholder={t("web.files.filesPage.searchPlaceholder")}
              value={props.searchValue}
              onValueChange={props.onSearchChange}
              onCancel={
                props.searchValue
                  ? () => {
                      props.onSearchChange("");
                    }
                  : !props.searchOpenByDefault
                    ? closeSearch
                    : () => {
                        inputRef.current?.blur();
                      }
              }
            />
          </form>
          {props.showFilterControl &&
            props.taskChoices &&
            props.onSelectTask && (
              <TaskFilterMenu
                choices={props.taskChoices}
                activeTask={props.activeTask}
                onSelect={props.onSelectTask}
                phone={props.phone}
              />
            )}
          {props.display && (
            <div className={css.toolbarEnd}>
              <DisplayControl display={props.display} phone={props.phone} />
            </div>
          )}
        </div>
      )}

      {!hideHeading && activeFilters.length > 0 && (
        <div className={css.activeFilters}>
          {activeFilters.map((chip) => (
            <Button
              key={chip.id}
              variant="secondary"
              size="sm"
              trailingIcon={X}
              aria-label={t("web.files.filesPage.removeFilter", {
                label: chip.label,
              })}
              onClick={chip.onRemove}
            >
              {chip.label}
            </Button>
          ))}
        </div>
      )}

      <FrameOfflineNotice />

      {props.notice && (
        <div className={css.activeFilters} role="status">
          <span className={css.statusNote}>{props.notice.text}</span>
          {props.notice.actionLabel && props.notice.onAction && (
            <Button
              variant="secondary"
              size="sm"
              onClick={props.notice.onAction}
            >
              {props.notice.actionLabel}
            </Button>
          )}
        </div>
      )}

      {props.loading ? (
        <div
          className={props.phone || props.mode === "list" ? css.rows : css.grid}
          aria-busy="true"
        >
          {[1, 2, 3, 4].map((slot) => (
            <Skeleton
              key={slot}
              className={
                props.phone || props.mode === "list"
                  ? css.loadingRow
                  : css.loadingTile
              }
              shape="block"
            />
          ))}
        </div>
      ) : props.empty ? (
        <div className={css.centerState}>
          <EmptyState
            role={props.empty.kind === "error" ? "alert" : "status"}
            reason="seal"
            sealPose={props.empty.kind === "error" ? "error" : "empty"}
            title={
              props.empty.kind === "space"
                ? t("web.files.filesPage.emptyTitle")
                : props.empty.kind === "query"
                  ? t("web.files.filesPage.noMatchTitle", {
                      query: props.empty.query ?? "",
                    })
                  : props.empty.kind === "filter"
                    ? t("web.files.filesPage.noFilterMatchTitle")
                    : props.empty.kind === "page-empty"
                      ? t("web.files.filesPage.pageEmptyTitle")
                      : t("web.files.filesPage.errorTitle")
            }
            description={
              props.empty.kind === "space"
                ? t("web.files.filesPage.emptyLine")
                : props.empty.kind === "query"
                  ? t("web.files.filesPage.noMatchLine")
                  : props.empty.kind === "filter"
                    ? t("web.files.filesPage.noFilterMatchLine")
                    : props.empty.kind === "page-empty"
                      ? t("web.files.filesPage.pageEmptyLine")
                      : t("web.files.filesPage.errorLine")
            }
            action={
              props.empty.actionLabel &&
              (props.empty.actionHref || props.empty.onAction) ? (
                <Button
                  variant="primary"
                  size="lg"
                  render={
                    props.empty.actionHref ? (
                      <a href={props.empty.actionHref} />
                    ) : undefined
                  }
                  onClick={props.empty.onAction}
                >
                  {props.empty.actionLabel}
                </Button>
              ) : undefined
            }
          />
          {props.empty.copyPrompt && (
            <Button variant="ghost" size="sm" onClick={props.empty.copyPrompt}>
              {props.empty.promptCopied
                ? t("web.files.filesPage.promptCopied")
                : t("web.files.filesPage.copyPrompt")}
            </Button>
          )}
        </div>
      ) : hitGroups.length > 0 ? (
        <>
          {props.matchCounts && (
            <MatchCountStrip
              counts={props.matchCounts}
              phone={props.phone}
              activeTask={props.activeTask}
              onToggleTask={props.onToggleTask}
            />
          )}
          <div
            className={css.hitGroups}
            data-list-keys="[data-file]"
            data-list-opener="[data-open-file]"
          >
            {hitGroups.map((group) => (
              <section
                key={group.taskId}
                id={`task-${group.taskId}`}
                className={css.hitGroup}
              >
                <h2 className={css.hitGroupTitle}>
                  {group.key} · {group.title}
                </h2>
                <ul className={css.rows} role="list">
                  {group.files.map((hit) => {
                    const hitKey = `${group.taskId}:${hit.id}:${String(hit.version ?? 0)}`;
                    const isExpanded = expandedHit === hitKey;
                    if (props.phone) {
                      return (
                        <li key={hitKey} data-file="">
                          <div className={css.hitPhoneWrap}>
                            <div className={css.hitPhoneTop}>
                              <span
                                className={css.phoneThumb}
                                aria-hidden="true"
                              >
                                <FileThumbnail
                                  preview={{ kind: "cover", file: hit.cover }}
                                  size="xs"
                                />
                              </span>
                              <span className={css.phoneBody}>
                                <span
                                  className={css.phoneTitle}
                                  title={hit.title}
                                >
                                  {hit.title}
                                </span>
                                {hit.warnings.length > 0 && (
                                  <span className={css.phoneMarks}>
                                    <StatusMarks warnings={hit.warnings} />
                                  </span>
                                )}
                              </span>
                              <IconButton
                                icon={isExpanded ? ChevronUp : ChevronDown}
                                label={t("web.files.filesPage.details")}
                                aria-expanded={isExpanded}
                                onClick={() => {
                                  setExpandedHit(
                                    isExpanded ? undefined : hitKey,
                                  );
                                }}
                              />
                            </div>
                            {isExpanded && (
                              <div className={css.hitPhoneDetails}>
                                <span className={css.hitHeader}>
                                  {hit.version !== undefined && (
                                    <Tag truncate={false}>
                                      {t("web.files.filesPage.versionTag", {
                                        version: hit.version,
                                      })}
                                    </Tag>
                                  )}
                                  <span className={css.hitMeta}>
                                    {hit.place}
                                  </span>
                                </span>
                                {hit.snippet && (
                                  <p className={css.hitSnippet} dir="auto">
                                    {hit.snippet}
                                  </p>
                                )}
                                {hit.searchedLabel && (
                                  <span className={css.hitMeta}>
                                    {hit.searchedLabel}
                                  </span>
                                )}
                                {hit.onOpen && (
                                  <div className={css.hitPhoneActions}>
                                    <Button
                                      variant="secondary"
                                      size="sm"
                                      data-open-file=""
                                      onClick={hit.onOpen}
                                    >
                                      {t("web.files.filesPage.openFile")}
                                    </Button>
                                  </div>
                                )}
                              </div>
                            )}
                          </div>
                        </li>
                      );
                    }
                    return (
                      <li key={hitKey} data-file="">
                        <ItemShell className={css.hitRow} onOpen={hit.onOpen}>
                          <span className={css.hitThumb} aria-hidden="true">
                            <FileThumbnail
                              preview={{ kind: "cover", file: hit.cover }}
                              fit="wide"
                            />
                          </span>
                          <span className={css.hitBody}>
                            <span className={css.hitHeader}>
                              <span className={css.tileTitle}>{hit.title}</span>
                              {hit.version !== undefined && (
                                <Tag truncate={false}>
                                  {t("web.files.filesPage.versionTag", {
                                    version: hit.version,
                                  })}
                                </Tag>
                              )}
                              <span className={css.hitMeta}>{hit.place}</span>
                            </span>
                            {hit.snippet && (
                              <p className={css.hitSnippet} dir="auto">
                                {hit.snippet}
                              </p>
                            )}
                            {hit.warnings.length > 0 && (
                              <StatusMarks warnings={hit.warnings} />
                            )}
                            {hit.searchedLabel && (
                              <span className={css.hitMeta}>
                                {hit.searchedLabel}
                              </span>
                            )}
                          </span>
                        </ItemShell>
                      </li>
                    );
                  })}
                </ul>
              </section>
            ))}
          </div>
        </>
      ) : props.phone ? (
        <ul
          className={css.rows}
          role="list"
          aria-label={title}
          data-list-keys="[data-file]"
          data-list-opener="[data-open-file]"
        >
          {items.map((item) => {
            const markCount = (item.toReview ? 1 : 0) + item.warnings.length;
            return (
              <li key={item.id} data-file="">
                <ItemShell className={css.phoneRow} onOpen={item.onOpen}>
                  <span className={css.phoneThumb} aria-hidden="true">
                    <FileThumbnail
                      preview={{ kind: "cover", file: item.cover }}
                      size="xs"
                    />
                  </span>
                  {markCount >= 2 ? (
                    <span className={css.phoneBody}>
                      <span className={css.phoneTitle} title={item.title}>
                        {item.title}
                      </span>
                      <span className={css.phoneMarks}>
                        <StatusMarks
                          toReview={item.toReview}
                          warnings={item.warnings}
                        />
                      </span>
                    </span>
                  ) : (
                    <>
                      <span className={css.phoneTitle} title={item.title}>
                        {item.title}
                      </span>
                      {markCount === 1 ? (
                        <span className={css.phoneMarksInline}>
                          <StatusMarks
                            toReview={item.toReview}
                            warnings={item.warnings}
                          />
                        </span>
                      ) : (
                        item.facts[0] && (
                          <span className={css.phoneFact} title={item.facts[0]}>
                            {item.facts[0]}
                          </span>
                        )
                      )}
                    </>
                  )}
                </ItemShell>
              </li>
            );
          })}
        </ul>
      ) : props.mode === "list" ? (
        <ul
          className={css.rows}
          role="list"
          aria-label={title}
          data-list-keys="[data-file]"
          data-list-opener="[data-open-file]"
        >
          {items.map((item) => (
            <li key={item.id} data-file="">
              <ItemShell className={css.desktopListRow} onOpen={item.onOpen}>
                <span className={css.desktopListThumb} aria-hidden="true">
                  <FileThumbnail
                    preview={{ kind: "cover", file: item.cover }}
                    fit="wide"
                  />
                </span>
                <span className={css.desktopListBody}>
                  <span className={css.tileTitle}>{item.title}</span>
                  {item.facts.length > 0 && (
                    <span className={css.tileFacts}>
                      {item.facts.join(" · ")}
                    </span>
                  )}
                </span>
                <span className={css.desktopListEnd}>
                  {item.toReview || item.warnings.length > 0 ? (
                    <StatusMarks
                      toReview={item.toReview}
                      warnings={item.warnings}
                    />
                  ) : (
                    <span className={css.statusLine}>{item.age}</span>
                  )}
                </span>
              </ItemShell>
            </li>
          ))}
        </ul>
      ) : (
        <ul
          className={css.grid}
          data-cols={wideGrid ? "5" : "4"}
          role="list"
          aria-label={title}
          data-list-keys="[data-file]"
          data-list-opener="[data-open-file]"
        >
          {items.map((item) => (
            <li key={item.id} data-file="">
              <ItemShell className={css.tile} onOpen={item.onOpen}>
                <span className={css.tileThumb} aria-hidden="true">
                  <FileThumbnail
                    preview={{ kind: "cover", file: item.cover }}
                    fit="wide"
                  />
                </span>
                <span className={css.tileMeta}>
                  <span className={css.tileTitle}>{item.title}</span>
                  {item.toReview ? (
                    <StatusMarks toReview warnings={[]} />
                  ) : (
                    <span className={css.statusLine}>{item.age}</span>
                  )}
                </span>
                {item.warnings.length > 0 && (
                  <StatusMarks warnings={item.warnings} />
                )}
                {item.facts.length > 0 && (
                  <span className={css.tileFacts}>
                    {item.facts.join(" · ")}
                  </span>
                )}
              </ItemShell>
            </li>
          ))}
        </ul>
      )}

      {props.paging &&
        (props.paging.canPrev ||
          props.paging.canNext ||
          props.paging.rangeLabel) && (
          <div className={css.pager}>
            {props.paging.onPrev && props.paging.canPrev && (
              <Button
                variant="secondary"
                size="sm"
                onClick={props.paging.onPrev}
              >
                {t("web.files.filesPage.previousPage")}
              </Button>
            )}
            {props.paging.rangeLabel && (
              <span className={css.pagerRange}>{props.paging.rangeLabel}</span>
            )}
            {props.paging.onNext && props.paging.canNext && (
              <Button
                variant="secondary"
                size="sm"
                onClick={props.paging.onNext}
              >
                {props.paging.nextLabel ?? t("web.files.filesPage.nextPage")}
              </Button>
            )}
          </div>
        )}

      {showPinned && props.pinned && (
        <FoldRow
          label={t("web.files.filesPage.pinnedCount", {
            count: props.pinned.records.length,
          })}
          defaultOpen={Boolean(props.pinned.failed)}
        >
          <Pinned
            headingLevel={2}
            size={props.phone ? "phone" : "M"}
            showAll
            state={
              props.pinned.failed
                ? { kind: "failed", onRetry: props.pinned.onRetry }
                : undefined
            }
            context={{ page: "space", spaceId: props.spaceId, view: "files" }}
            pins={props.pinned.records}
          />
        </FoldRow>
      )}
    </div>
  );
}
