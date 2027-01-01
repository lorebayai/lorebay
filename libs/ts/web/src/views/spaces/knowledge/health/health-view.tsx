"use client";

import { useLocale, useTranslations } from "#translator";
import { BulkAction, BulkActionBar } from "@lorebay/ui/bulk-action-bar";
import { Button } from "@lorebay/ui/button";
import { Checkbox, CheckboxIndicator } from "@lorebay/ui/checkbox";
import { Cover } from "@lorebay/ui/cover";
import { useFormats } from "@lorebay/ui/format";
import { Icon } from "@lorebay/ui/icon";
import { IconButton } from "@lorebay/ui/icon-button";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { MarkdownView } from "@lorebay/ui/markdown-view";
import {
  Menu,
  MenuContent,
  MenuGroup,
  MenuGroupLabel,
  MenuItem,
  MenuItemIndicator,
  MenuRadioGroup,
  MenuRadioItem,
  MenuSeparator,
  MenuTrigger,
} from "@lorebay/ui/menu";
import { Notice } from "@lorebay/ui/notice";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import { observeBlockScrollEdges } from "@lorebay/ui/scroll-edges";
import { Dock } from "@lorebay/ui/space-list";
import { Spine } from "@lorebay/ui/spine";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { Ellipsis, FileText, Unlink } from "lucide-react";
import {
  useContext,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import type { KnowledgeHealthItem } from "../../../../api/knowledge";
import {
  FrameWebBase,
  PhoneWorkspaceFooter,
  useAppFrameCompact,
} from "../../../../shell/app-frame";
import { copyText } from "../../../../shell/copy-text";
import { FrameOfflineNotice } from "../../../../shell/frame-offline-notice";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import {
  sceneScopeKey,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import { NoListMatches, PageListState } from "../../../../shell/state-view";
import {
  displayCalendarDate,
  entriesIn,
  knowledgeLinks,
  type Folder,
} from "../library/model";
import {
  entryFolderHue,
  entryHasChangeWaiting,
  groupHealthItems,
  isFiveGroupFlag,
  knowledgeAddress,
  resolveBrokenTargets,
  type FiveGroupFlag,
} from "./health-model";
import css from "./health-view.module.css";

export interface HealthSelectedEntry {
  id: string;
  body: string;
  href: string;
  editHref?: string;
  waitingHref?: string;
  folderName: string;
  version?: number;
  reviewDate?: string;
}

export interface HealthViewProps extends SceneNavigation {
  items: readonly KnowledgeHealthItem[];
  folders: readonly { path: string; name: string }[];
  tree: Folder;
  phone: boolean;
  role?: "owner" | "admin" | "contributor" | "viewer";
  canWrite: boolean;
  readOnlyReason?: string;
  spaceBanner?: ReactNode;
  folder?: string;
  hasMore?: boolean;
  loadingMore?: boolean;
  loadError?: string;
  selected?: { entryId: string; flag: FiveGroupFlag };
  openedEntry?: HealthSelectedEntry;
  receipt?: { tone: "success" | "warning"; message: string };
  failure?: WriteOutcome;
  markPending?: boolean;
  onSelect: (entryId: string, flag: FiveGroupFlag) => void;
  onCloseDetail?: () => void;
  onFolderChange: (folder?: string) => void;
  onLoadMore?: () => void;
  onRetry?: () => void;
  onBack: () => void;
  onOpenEntry: (entry: HealthSelectedEntry) => void;
  onEditEntry: (entry: HealthSelectedEntry) => void;
  onOpenWaiting?: (href: string) => void;
  onMark: (
    targets: readonly { id: string; version: number }[],
  ) => void | Promise<void>;
}

const iso = (s: string) => `\u2068${s}\u2069`;
const groupKeys = {
  broken_link: "web.library.health.groupBrokenLinks",
  review_date_passed: "web.library.health.groupCheckDatePassed",
  changed_since_marked_up_to_date: "web.library.health.groupChangedSinceCheck",
  orphaned: "web.library.health.groupNothingLinksHere",
  unused: "web.library.health.groupNotRead",
} as const;

function useScrollEdges(ref: React.RefObject<HTMLElement | null>) {
  useLayoutEffect(() =>
    ref.current ? observeBlockScrollEdges(ref.current) : undefined,
  );
}

export function HealthView(props: HealthViewProps) {
  const frameBase = useContext(FrameWebBase);
  const webBase = props.webBase ?? frameBase;
  if (!knowledgeAddress({ ...props, webBase }, "health")) {
    return (
      <AddressStateView
        state="unknown"
        phone={props.phone}
        onBack={props.onBack}
      />
    );
  }
  return (
    <HealthContents key={sceneScopeKey(props)} {...props} webBase={webBase} />
  );
}

function HealthContents(props: HealthViewProps & { webBase: string }) {
  const {
    items,
    folders,
    tree,
    phone,
    role,
    canWrite,
    readOnlyReason,
    spaceBanner,
    folder,
    hasMore = false,
    loadingMore = false,
    loadError,
    selected,
    openedEntry,
    receipt,
    failure,
    markPending = false,
    webBase,
    onSelect,
    onCloseDetail,
    onFolderChange,
    onLoadMore,
    onRetry,
    onBack,
    onOpenEntry,
    onEditEntry,
    onOpenWaiting,
    onMark,
  } = props;
  const t = useTranslations();
  const locale = useLocale();
  const format = useFormats();
  const compact = useAppFrameCompact();
  const columnRef = useRef<HTMLDivElement>(null);
  const paperRef = useRef<HTMLDivElement>(null);
  useScrollEdges(columnRef);
  useScrollEdges(paperRef);

  const [selecting, setSelecting] = useState(false);
  const [checkedIds, setCheckedIds] = useState<readonly string[]>([]);
  const [copyStatus, setCopyStatus] = useState("");
  const [manualCopy, setManualCopy] = useState<string | undefined>();

  const editable = canWrite && !readOnlyReason && role !== "viewer";
  const groups = useMemo(() => groupHealthItems(items, role), [items, role]);
  const markable = useMemo(() => {
    const byId = new Map<string, KnowledgeHealthItem>();
    for (const group of groups) {
      for (const row of group.rows) {
        if (row.entry.can_mark && !byId.has(row.entry.id))
          byId.set(row.entry.id, row.entry);
      }
    }
    return [...byId.values()];
  }, [groups]);
  const canSelect = editable && markable.length > 0;
  const checked = useMemo(() => {
    if (!selecting || !canSelect) return [];
    const allowed = new Set(markable.map(({ id }) => id));
    return checkedIds.filter((id) => allowed.has(id));
  }, [canSelect, checkedIds, markable, selecting]);
  const allSelected = markable.length > 0 && checked.length === markable.length;
  const folderLabel = folder
    ? (folders.find((item) => item.path.toLowerCase() === folder.toLowerCase())
        ?.name ?? folder)
    : undefined;
  const isSpaceEmpty = !folder && groups.length === 0 && !hasMore && !loadError;
  const isFilteredEmpty =
    Boolean(folder) && groups.length === 0 && !hasMore && !loadError;
  const selectedEntry = selected
    ? items.find(({ id }) => id === selected.entryId)
    : undefined;
  const selectedFlags = useMemo(
    () =>
      selectedEntry
        ? selectedEntry.flags.filter(
            (f): f is typeof f & { flag: FiveGroupFlag } =>
              isFiveGroupFlag(f.flag) &&
              (role !== "viewer" ||
                f.flag === "broken_link" ||
                f.flag === "review_date_passed"),
          )
        : [],
    [role, selectedEntry],
  );
  const activeFlag = selected
    ? (selectedFlags.find((f) => f.flag === selected.flag) ?? selectedFlags[0])
    : undefined;
  const secondaryFlags = activeFlag
    ? selectedFlags.filter((f) => f.flag !== activeFlag.flag)
    : [];
  const brokenTargets = useMemo(
    () =>
      activeFlag?.flag === "broken_link" &&
      openedEntry?.body &&
      openedEntry.id === selectedEntry?.id
        ? resolveBrokenTargets(
            openedEntry.body,
            tree,
            webBase,
            activeFlag.count ?? 0,
          )
        : [],
    [activeFlag, openedEntry, selectedEntry, tree, webBase],
  );
  const knowledgeBase = knowledgeAddress(props, undefined) ?? "";
  const entryLinks = useMemo(
    () =>
      knowledgeLinks(tree, knowledgeBase, entriesIn(tree), {
        base: webBase,
        navigation: props.navigation,
      }).markdown,
    [knowledgeBase, props.navigation, tree, webBase],
  );

  const exitSelection = () => {
    setSelecting(false);
    setCheckedIds([]);
  };
  const toggleChecked = (id: string, on: boolean) => {
    setCheckedIds((cur) =>
      on
        ? cur.includes(id)
          ? cur
          : [...cur, id]
        : cur.filter((x) => x !== id),
    );
  };
  const submitBulk = () => {
    const targets = checked.flatMap((id) => {
      const entry = markable.find((item) => item.id === id);
      return entry ? [{ id: entry.id, version: entry.version }] : [];
    });
    if (!targets.length || markPending) return;
    exitSelection();
    void onMark(targets);
  };
  const copyLink = async (href: string) => {
    const absolute = new URL(href, webBase).href;
    try {
      await copyText(absolute);
      setManualCopy(undefined);
      setCopyStatus(t("web.library.health.linkCopied"));
    } catch {
      setManualCopy(absolute);
      setCopyStatus(t("web.library.health.linkCopyManual"));
    }
  };
  const headline = (flag: FiveGroupFlag, count?: number) => {
    if (flag === "broken_link")
      return t("web.library.health.brokenLinksSentence", { count: count ?? 1 });
    if (flag === "review_date_passed")
      return t("web.library.health.isStillRight");
    if (flag === "changed_since_marked_up_to_date")
      return t("web.library.health.changedSinceCheckSentence");
    return t(
      flag === "orphaned"
        ? "web.library.health.nothingLinksHereSentence"
        : "web.library.health.notReadSentence",
    );
  };

  const columnMenu = (onCover: boolean) => {
    if (!canSelect && folders.length === 0) return null;
    return (
      <Menu presentation={phone ? "sheet" : "auto"}>
        <MenuTrigger
          render={
            <IconButton
              className={onCover ? css.coverIcon : undefined}
              size={phone ? "touch" : "sm"}
              icon={Ellipsis}
              label={t("web.library.health.options")}
            />
          }
        />
        <MenuContent>
          {canSelect && !selecting && (
            <MenuItem
              onSelect={() => {
                setSelecting(true);
                setCheckedIds([]);
              }}
            >
              {t("web.library.health.selectSeveral")}
            </MenuItem>
          )}
          {folders.length > 0 && (
            <>
              {canSelect && !selecting && <MenuSeparator />}
              <MenuGroup>
                <MenuGroupLabel>
                  {t("web.library.health.filterFolder")}
                </MenuGroupLabel>
                <MenuRadioGroup
                  aria-label={t("web.library.health.filterFolder")}
                  value={folder ?? "all"}
                  onValueChange={(value) => {
                    if (typeof value !== "string") return;
                    exitSelection();
                    onFolderChange(value === "all" ? undefined : value);
                  }}
                >
                  <MenuRadioItem value="all" closeOnSelect>
                    {t("web.library.health.filterAllFolders")}
                    <MenuItemIndicator keepMounted />
                  </MenuRadioItem>
                  {folders.map((item) => (
                    <MenuRadioItem
                      key={item.path}
                      value={item.path}
                      closeOnSelect
                    >
                      <bdi>{item.name}</bdi>
                      <MenuItemIndicator keepMounted />
                    </MenuRadioItem>
                  ))}
                </MenuRadioGroup>
              </MenuGroup>
            </>
          )}
        </MenuContent>
      </Menu>
    );
  };

  const filterLine = folderLabel && (
    <div className={css.filterLine}>
      <span>
        {t("web.library.health.inFolder", { folder: iso(folderLabel) })}
      </span>
      <span aria-hidden="true">·</span>
      <button
        type="button"
        className={css.clearFilter}
        onClick={() => {
          exitSelection();
          onFolderChange(undefined);
        }}
      >
        {t("web.library.health.clear")}
      </button>
    </div>
  );

  const listGroups = (
    <div className={css.groups}>
      {groups.map((group) => (
        <section
          key={group.flag}
          className={css.group}
          aria-label={t(groupKeys[group.flag])}
        >
          <h3 className={css.groupLabel}>{t(groupKeys[group.flag])}</h3>
          <ul className={css.rowList}>
            {group.rows.map((row) => {
              const isSelected =
                !selecting &&
                selected?.entryId === row.entry.id &&
                activeFlag?.flag === row.flag;
              const countNode = row.flag === "broken_link" &&
                row.count !== undefined && (
                  <span className={css.rowCount}>
                    {format.number(row.count)}
                  </span>
                );
              const markableRow = selecting && canSelect && row.entry.can_mark;
              return (
                <li key={`${row.entry.id}:${row.flag}`} className={css.rowItem}>
                  {markableRow ? (
                    <label className={css.selectRow}>
                      <Checkbox
                        aria-label={t("web.library.health.selectEntry", {
                          name: iso(row.entry.name),
                        })}
                        checked={checked.includes(row.entry.id)}
                        onCheckedChange={(on) => {
                          toggleChecked(row.entry.id, on === true);
                        }}
                      >
                        <CheckboxIndicator />
                      </Checkbox>
                      <span className={css.rowName} title={row.entry.name}>
                        <bdi>{row.entry.name}</bdi>
                      </span>
                      {countNode}
                    </label>
                  ) : (
                    <button
                      type="button"
                      className={css.row}
                      data-health-row=""
                      data-selected={isSelected || undefined}
                      aria-current={isSelected ? "true" : undefined}
                      disabled={selecting}
                      onClick={() => {
                        onSelect(row.entry.id, row.flag);
                      }}
                    >
                      <Icon className={css.rowIcon} icon={FileText} />
                      <span className={css.rowName} title={row.entry.name}>
                        <bdi>{row.entry.name}</bdi>
                      </span>
                      {countNode}
                    </button>
                  )}
                </li>
              );
            })}
          </ul>
        </section>
      ))}
      {hasMore && onLoadMore && (
        <div className={css.more}>
          <Button
            variant="ghost"
            size={phone ? "touch" : "sm"}
            disabled={loadingMore}
            onClick={onLoadMore}
          >
            {loadingMore
              ? t("web.library.health.loadingMore")
              : t("web.library.health.showMore")}
          </Button>
        </div>
      )}
    </div>
  );

  const problemActions = (
    flag: FiveGroupFlag,
    entry: KnowledgeHealthItem,
    stacked: boolean,
  ) => {
    const canMark = editable && entry.can_mark && Boolean(openedEntry);
    const size = stacked ? "touch" : "lg";
    const mainVariant = selecting ? "secondary" : "primary";
    if (flag === "broken_link") {
      return editable && openedEntry ? (
        <Button
          variant={mainVariant}
          size={size}
          onClick={() => {
            onEditEntry(openedEntry);
          }}
        >
          {t("web.library.health.editLinks")}
        </Button>
      ) : null;
    }
    if (flag === "review_date_passed") {
      return canMark || (editable && openedEntry) ? (
        <>
          {canMark && (
            <Button
              variant={mainVariant}
              size={size}
              disabled={markPending}
              onClick={() => {
                void onMark([{ id: entry.id, version: entry.version }]);
              }}
            >
              {t("web.library.health.stillRight")}
            </Button>
          )}
          {openedEntry && (
            <Button
              variant="secondary"
              size={size}
              onClick={() => {
                onEditEntry(openedEntry);
              }}
            >
              {t("web.library.health.edit")}
            </Button>
          )}
        </>
      ) : null;
    }
    if (flag === "changed_since_marked_up_to_date") {
      return canMark ? (
        <Button
          variant={mainVariant}
          size={size}
          disabled={markPending}
          onClick={() => {
            void onMark([{ id: entry.id, version: entry.version }]);
          }}
        >
          {t("web.library.health.stillRight")}
        </Button>
      ) : null;
    }
    return openedEntry ? (
      <Button
        variant="secondary"
        size={size}
        onClick={() => {
          onOpenEntry(openedEntry);
        }}
      >
        {t("web.library.health.openEntry")}
      </Button>
    ) : null;
  };

  const metaFields = selectedEntry && (
    <dl className={css.metaList}>
      {openedEntry?.folderName && (
        <div className={css.metaRow}>
          <dt>{t("web.library.health.metaFolder")}</dt>
          <dd>
            <bdi>{openedEntry.folderName}</bdi>
          </dd>
        </div>
      )}
      <div className={css.metaRow}>
        <dt>{t("web.library.health.metaVersion")}</dt>
        <dd>
          {t("web.library.health.versionNumber", {
            version: selectedEntry.version,
          })}
        </dd>
      </div>
      {selectedEntry.review_date && (
        <div className={css.metaRow}>
          <dt>{t("web.library.health.metaReviewDate")}</dt>
          <dd>
            {displayCalendarDate(locale, selectedEntry.review_date, true)}
          </dd>
        </div>
      )}
    </dl>
  );

  const secondaryFlagList = selectedEntry && secondaryFlags.length > 0 && (
    <div className={css.secondaryFlags}>
      <h3>{t("web.library.health.alsoFlagged")}</h3>
      <ul>
        {secondaryFlags.map((flag) => (
          <li key={flag.flag}>
            <button
              type="button"
              className={css.secondaryFlagButton}
              onClick={() => {
                onSelect(selectedEntry.id, flag.flag);
              }}
            >
              {headline(flag.flag, flag.count)}
            </button>
          </li>
        ))}
      </ul>
    </div>
  );

  const writeStatus = (receipt || failure) && (
    <>
      {receipt && (
        <Notice role="status" tone={receipt.tone}>
          {receipt.message}
        </Notice>
      )}
      <OutcomeLine outcome={failure} />
    </>
  );

  const actionsForPhone =
    selectedEntry && activeFlag
      ? problemActions(activeFlag.flag, selectedEntry, true)
      : null;
  const detail =
    selectedEntry && activeFlag ? (
      <div className={css.detail}>
        <Cover
          variant="entry"
          hue={entryFolderHue(selectedEntry.path)}
          title={selectedEntry.name}
          phoneBack={
            phone && onCloseDetail
              ? { label: t("web.library.health.title"), onBack: onCloseDetail }
              : undefined
          }
        >
          {openedEntry && (
            <Menu presentation={phone ? "sheet" : "auto"}>
              <MenuTrigger
                render={
                  <IconButton
                    className={css.coverIcon}
                    size={phone ? "touch" : "page-action"}
                    icon={Ellipsis}
                    label={t("web.library.health.moreForEntry", {
                      name: iso(selectedEntry.name),
                    })}
                  />
                }
              />
              <MenuContent>
                <MenuItem
                  onSelect={() => {
                    onOpenEntry(openedEntry);
                  }}
                >
                  {t("web.library.health.openEntry")}
                </MenuItem>
                <MenuItem
                  onSelect={() => {
                    void copyLink(openedEntry.href);
                  }}
                >
                  {t("web.library.health.copyLink")}
                </MenuItem>
              </MenuContent>
            </Menu>
          )}
        </Cover>
        <div ref={paperRef} className={css.paper}>
          <div className={css.paperGrid}>
            <div className={css.mainColumn}>
              {writeStatus}
              {manualCopy && (
                <ManualCopy
                  value={manualCopy}
                  label={t("web.library.health.linkLabel")}
                />
              )}
              <section className={css.problemBand}>
                <div
                  className={css.problemHead}
                  data-has-list={
                    activeFlag.flag === "broken_link" &&
                    brokenTargets.length > 0
                      ? ""
                      : undefined
                  }
                >
                  <h2>{headline(activeFlag.flag, activeFlag.count)}</h2>
                  {(!phone || !compact) && (
                    <div className={css.problemActions}>
                      {problemActions(activeFlag.flag, selectedEntry, false)}
                    </div>
                  )}
                </div>
                {(activeFlag.flag === "review_date_passed" ||
                  activeFlag.flag === "changed_since_marked_up_to_date") &&
                  editable &&
                  !selectedEntry.can_mark && (
                    <p className={css.samePartyNote}>
                      {t("web.library.health.samePartyNote")}
                    </p>
                  )}
                {activeFlag.flag === "broken_link" &&
                  brokenTargets.length > 0 && (
                    <ul className={css.brokenList}>
                      {brokenTargets.map((label, index) => (
                        <li
                          key={`${label}:${String(index)}`}
                          className={css.brokenRow}
                        >
                          <Icon icon={Unlink} />
                          <span>
                            <bdi>{label}</bdi>
                          </span>
                        </li>
                      ))}
                    </ul>
                  )}
              </section>
              {entryHasChangeWaiting(selectedEntry) && (
                <div className={css.waitingNote}>
                  <span>{t("web.library.health.changeWaitingNote")}</span>
                  {openedEntry?.waitingHref && onOpenWaiting && (
                    <button
                      type="button"
                      className={css.waitingLink}
                      onClick={() => {
                        onOpenWaiting(openedEntry.waitingHref as string);
                      }}
                    >
                      {t("web.library.health.reviewChange")}
                    </button>
                  )}
                </div>
              )}
              {openedEntry && openedEntry.id === selectedEntry.id && (
                <MarkdownView
                  className={css.prose}
                  markdown={openedEntry.body}
                  entries={entryLinks}
                />
              )}
              {!phone && (
                <div className={css.narrowFooter}>
                  {secondaryFlagList}
                  <details className={css.detailsFold}>
                    <summary>{t("web.library.history.details")}</summary>
                    {metaFields}
                  </details>
                </div>
              )}
            </div>
            {!phone && (
              <aside className={css.sideColumn}>
                {metaFields}
                {openedEntry && (
                  <Button
                    variant="secondary"
                    size="sm"
                    onClick={() => {
                      onOpenEntry(openedEntry);
                    }}
                  >
                    {t("web.library.health.openEntry")}
                  </Button>
                )}
                {secondaryFlagList}
              </aside>
            )}
          </div>
        </div>
        {phone && compact && actionsForPhone && (
          <PhoneWorkspaceFooter>
            <div
              className={css.phoneDock}
              role="group"
              aria-label={t("web.library.health.title")}
            >
              <Dock>
                <div className={css.phoneDockActions}>{actionsForPhone}</div>
              </Dock>
            </div>
          </PhoneWorkspaceFooter>
        )}
      </div>
    ) : (
      <>
        {writeStatus && <div className={css.paneStatus}>{writeStatus}</div>}
        <div className={css.choosePrompt}>
          <p>
            {t(
              groups.length === 0 && hasMore
                ? "web.library.health.showMore"
                : "web.library.health.chooseEntry",
            )}
          </p>
        </div>
      </>
    );

  const showPhoneDetail =
    phone && Boolean(selected && selectedEntry) && !selecting;
  const notices = (
    <>
      <VisuallyHidden role="status">{copyStatus}</VisuallyHidden>
      {spaceBanner}
      {isSpaceEmpty && writeStatus}
      {readOnlyReason && !isSpaceEmpty && (
        <Notice role="status" tone="stale">
          {readOnlyReason}
        </Notice>
      )}
      <FrameOfflineNotice />
      {loadError && (
        <Notice
          tone="danger"
          action={
            onRetry
              ? { label: t("web.library.health.retry"), onClick: onRetry }
              : undefined
          }
        >
          {loadError}
        </Notice>
      )}
    </>
  );

  return (
    <article
      className={css.page}
      data-health-view=""
      data-page-column="library"
      data-phone={phone || undefined}
      data-phone-header={phone && !isSpaceEmpty ? "" : undefined}
      data-detail={showPhoneDetail || undefined}
    >
      {!phone && !isSpaceEmpty && (
        <header className={css.pageHeader}>
          <h1>{t("web.library.header.title")}</h1>
        </header>
      )}
      {notices}
      {isSpaceEmpty ? (
        <div className={css.emptyState}>
          <PageListState
            title={t("web.library.health.noneNeedCare")}
            line={t("web.library.health.noneNeedCareLine")}
            action={{
              label: t("web.library.health.backToKnowledge"),
              onClick: onBack,
            }}
          />
        </div>
      ) : showPhoneDetail ? (
        detail
      ) : phone ? (
        selecting && canSelect ? (
          <BulkActionBar
            variant="phone"
            selectedCount={checked.length}
            allSelected={allSelected}
            onCancel={exitSelection}
            onToggleAll={() => {
              setCheckedIds(allSelected ? [] : markable.map(({ id }) => id));
            }}
            actions={
              <BulkAction
                variant="primary"
                size="touch"
                disabled={checked.length === 0 || markPending}
                onClick={submitBulk}
              >
                {t("web.library.health.markUpToDate")}
              </BulkAction>
            }
          >
            {writeStatus}
            {filterLine}
            {listGroups}
          </BulkActionBar>
        ) : (
          <div className={css.phoneSheet}>
            <Cover
              variant="folder"
              hue="rules"
              title={t("web.library.health.title")}
              phoneBack={{ label: t("web.library.header.title"), onBack }}
            >
              {columnMenu(true)}
            </Cover>
            <div className={css.phoneBody}>
              {writeStatus}
              {filterLine}
              {isFilteredEmpty ? (
                <NoListMatches
                  message={t("web.library.health.noMatches")}
                  onClear={() => {
                    onFolderChange(undefined);
                  }}
                />
              ) : (
                listGroups
              )}
            </div>
          </div>
        )
      ) : (
        <div className={css.sheet}>
          <Spine
            folder={{
              id: "knowledge",
              name: t("web.library.header.title"),
              hue: "rules",
            }}
            depth={0}
            onOpen={onBack}
          />
          <div ref={columnRef} className={css.column}>
            <div className={css.columnHead}>
              <h2>{t("web.library.health.title")}</h2>
              {selecting
                ? checked.length === 0 && (
                    <Button variant="ghost" size="sm" onClick={exitSelection}>
                      {t("web.library.health.cancel")}
                    </Button>
                  )
                : columnMenu(false)}
            </div>
            {filterLine}
            {!isFilteredEmpty && listGroups}
          </div>
          <div className={css.pane}>
            {isFilteredEmpty ? (
              <>
                {writeStatus && (
                  <div className={css.paneStatus}>{writeStatus}</div>
                )}
                <div className={css.choosePrompt}>
                  <NoListMatches
                    message={t("web.library.health.noMatches")}
                    onClear={() => {
                      onFolderChange(undefined);
                    }}
                  />
                </div>
              </>
            ) : (
              detail
            )}
            {selecting && canSelect && (
              <BulkActionBar
                className={css.bulkBar}
                variant="docked"
                selectedCount={checked.length}
                actions={
                  <>
                    <BulkAction
                      variant="ghost"
                      size="sm"
                      onClick={exitSelection}
                    >
                      {t("web.library.health.cancel")}
                    </BulkAction>
                    <BulkAction
                      variant="primary"
                      size="sm"
                      disabled={checked.length === 0 || markPending}
                      onClick={submitBulk}
                    >
                      {t("web.library.health.markUpToDate")}
                    </BulkAction>
                  </>
                }
              />
            )}
          </div>
        </div>
      )}
    </article>
  );
}
