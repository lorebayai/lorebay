"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { DisplayMenu, type DisplayMenuProps } from "@lorebay/ui/display-menu";
import { EmptyState } from "@lorebay/ui/empty-state";
import { FileListRow } from "@lorebay/ui/file-list-row";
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
import { Tag } from "@lorebay/ui/tag";
import { ListFilter, Search } from "lucide-react";
import { useEffect, useRef, useState } from "react";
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

export type FilesListViewProps = {
  spaceId: string;
  phone: boolean;
  mode: "grid" | "list";
  items?: readonly FilesListItem[];
  hitGroups?: readonly FilesHitGroup[];
  matchCounts?: readonly {
    readonly taskId: string;
    readonly key: string;
    readonly count: number;
  }[];
  activeTask?: string;
  taskChoices?: readonly FilesTaskChoice[];
  onSelectTask?: (taskId: string | undefined) => void;
  searchValue: string;
  searchOpenByDefault: boolean;
  showSearchControl: boolean;
  showFilterControl: boolean;
  onSearchChange: (value: string) => void;
  onSearchSubmit?: () => void;
  display?: Omit<DisplayMenuProps, "presentation">;
  pinned?: {
    records: readonly PinnedRecord[];
    failed?: boolean;
    onRetry: () => void;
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
    kind: "space" | "query" | "filter" | "error";
    query?: string;
    actionLabel: string;
    actionHref?: string;
    onAction?: () => void;
    copyPrompt?: () => void;
    promptCopied?: boolean;
  };
};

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
          <Button
            variant={activeTask ? "secondary" : "ghost"}
            size="sm"
            leadingIcon={ListFilter}
          >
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

/** Unified Files list: grid or list rows, search hits, pins disclosure, and centered states. */
export function FilesListView(props: FilesListViewProps) {
  const t = useTranslations();
  const title = filesTitle(t);
  const [searchOpened, setSearchOpened] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);
  const searchIconRef = useRef<HTMLButtonElement>(null);

  const searchExpanded =
    props.showSearchControl &&
    (props.searchOpenByDefault || searchOpened || props.searchValue.length > 0);

  useEffect(() => {
    if (searchOpened) inputRef.current?.focus();
  }, [searchOpened]);

  const hideHeading =
    props.empty?.kind === "space" ||
    (props.empty?.kind === "error" && !props.searchValue);
  const showPinned = Boolean(
    props.pinned &&
    (props.pinned.records.length > 0 || props.pinned.failed) &&
    props.empty?.kind !== "space",
  );
  const items = props.items ?? [];
  const hitGroups = props.hitGroups ?? [];

  function closeSearch() {
    setSearchOpened(false);
    props.onSearchChange("");
    searchIconRef.current?.focus();
  }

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
                  label={t("web.files.filesPage.searchFiles")}
                  onClick={() => {
                    setSearchOpened(true);
                  }}
                />
              )}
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
                <DisplayMenu
                  {...props.display}
                  presentation={props.phone ? "sheet" : "popover"}
                />
              )}
            </div>
          )}
        </div>
      )}

      {!hideHeading && searchExpanded && (
        <div className={css.toolbar}>
          <form
            className={css.searchWrap}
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
                !props.searchOpenByDefault && !props.searchValue
                  ? closeSearch
                  : props.searchValue
                    ? () => {
                        props.onSearchChange("");
                      }
                    : undefined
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
              <DisplayMenu
                {...props.display}
                presentation={props.phone ? "sheet" : "popover"}
              />
            </div>
          )}
        </div>
      )}

      <FrameOfflineNotice />

      {props.empty ? (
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
                    : t("web.files.filesPage.errorTitle")
            }
            description={
              props.empty.kind === "space"
                ? t("web.files.filesPage.emptyLine")
                : props.empty.kind === "query"
                  ? t("web.files.filesPage.noMatchLine")
                  : props.empty.kind === "filter"
                    ? t("web.files.filesPage.noFilterMatchLine")
                    : t("web.files.filesPage.errorLine")
            }
            action={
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
          {props.matchCounts && props.matchCounts.length > 0 && (
            <div
              className={css.taskStrip}
              aria-label={t("web.files.filesPage.tasksWithMatches")}
            >
              <span className={css.taskStripLabel}>
                {t("web.files.filesPage.tasksWithMatches")}
              </span>
              {props.matchCounts.map((entry) => {
                const selected = props.activeTask === entry.taskId;
                return (
                  <Button
                    key={entry.taskId}
                    variant={selected ? "secondary" : "ghost"}
                    size="sm"
                    onClick={() => {
                      props.onSelectTask?.(selected ? undefined : entry.taskId);
                    }}
                  >
                    {t("web.files.filesPage.taskMatchChip", {
                      key: entry.key,
                      count: entry.count,
                    })}
                  </Button>
                );
              })}
            </div>
          )}
          <div className={css.hitGroups}>
            {hitGroups.map((group) => (
              <section key={group.taskId} className={css.hitGroup}>
                <h2 className={css.hitGroupTitle}>
                  {group.key} · {group.title}
                </h2>
                <ul className={css.rows} role="list">
                  {group.files.map((hit) => (
                    <li key={`${hit.id}:${String(hit.version ?? 0)}`}>
                      <button
                        type="button"
                        className={css.hitRow}
                        onClick={hit.onOpen}
                      >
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
                            <span className={css.hitPlace}>{hit.place}</span>
                          </span>
                          {hit.snippet && (
                            <p className={css.hitSnippet} dir="auto">
                              {hit.snippet}
                            </p>
                          )}
                          {hit.warnings.length > 0 && (
                            <span className={css.tileWarning}>
                              {hit.warnings.join(" · ")}
                            </span>
                          )}
                          {hit.searchedLabel && (
                            <span className={css.hitMeta}>
                              {hit.searchedLabel}
                            </span>
                          )}
                        </span>
                      </button>
                    </li>
                  ))}
                </ul>
              </section>
            ))}
          </div>
        </>
      ) : props.phone ? (
        <ul className={css.rows} role="list" aria-label={title}>
          {items.map((item) => {
            const end = item.toReview
              ? t("web.files.filesPage.toReview")
              : (item.warnings[0] ?? item.facts[0]);
            return (
              <li key={item.id}>
                <button
                  type="button"
                  className={css.phoneRow}
                  onClick={item.onOpen}
                >
                  <span className={css.phoneThumb} aria-hidden="true">
                    <FileThumbnail
                      preview={{ kind: "cover", file: item.cover }}
                      size="xs"
                    />
                  </span>
                  <span className={css.phoneTitle}>{item.title}</span>
                  {end && (
                    <span
                      className={css.tileEnd}
                      data-tone={item.toReview ? "to-review" : undefined}
                    >
                      {item.toReview && (
                        <span className={css.dot} aria-hidden="true" />
                      )}
                      {end}
                    </span>
                  )}
                </button>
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
            <FileListRow
              key={item.id}
              id={item.id}
              title={item.title}
              description={[...item.warnings, ...item.facts].join(" · ")}
              cover={item.cover}
              mark={
                item.toReview
                  ? t("web.files.filesPage.toReview")
                  : item.warnings[0]
              }
              markTone={item.toReview ? "to-review" : undefined}
              warning={!item.toReview && item.warnings.length > 0}
              reviewAge={
                !item.toReview && item.warnings.length === 0
                  ? item.age
                  : undefined
              }
              phone={false}
              onOpen={item.onOpen}
            />
          ))}
        </ul>
      ) : (
        <ul className={css.grid} role="list" aria-label={title}>
          {items.map((item) => (
            <li key={item.id}>
              <button type="button" className={css.tile} onClick={item.onOpen}>
                <span className={css.tileThumb} aria-hidden="true">
                  <FileThumbnail
                    preview={{ kind: "cover", file: item.cover }}
                    fit="wide"
                  />
                </span>
                <span className={css.tileMeta}>
                  <span className={css.tileTitle}>{item.title}</span>
                  <span
                    className={css.tileEnd}
                    data-tone={item.toReview ? "to-review" : undefined}
                  >
                    {item.toReview && (
                      <span className={css.dot} aria-hidden="true" />
                    )}
                    {item.toReview
                      ? t("web.files.filesPage.toReview")
                      : item.age}
                  </span>
                </span>
                {item.warnings.length > 0 && (
                  <span className={css.tileWarning}>
                    {item.warnings.join(" · ")}
                  </span>
                )}
                {item.facts.length > 0 && (
                  <span className={css.tileFacts}>
                    {item.facts.join(" · ")}
                  </span>
                )}
              </button>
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
