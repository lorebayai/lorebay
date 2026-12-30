"use client";

import { useTranslations } from "#translator";
import {
  Command,
  CommandEmpty,
  CommandGroup,
  CommandGroupLabel,
  CommandInput,
  CommandItem,
  CommandItemIcon,
  CommandList,
} from "@ui-sdk/react/command";
import {
  createDialogController,
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogTitle,
  DialogTrigger,
} from "@ui-sdk/react/dialog";
import { ArrowLeft, ChevronRight, Keyboard, Search } from "lucide-react";
import {
  useEffect,
  useEffectEvent,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactElement,
  type ReactNode,
  type RefObject,
} from "react";
import { useFormats } from "../../format";
import { Icon, type IconProps } from "../../icon";
import { Button } from "../button";
import { Tag } from "../tag";
import { VisuallyHidden } from "../visually-hidden";
import {
  isPartialKey,
  parseCompleteKey,
  searchKey,
  searchNames,
} from "./command-palette-search";
import styles from "./command-palette.module.css";

export type CommandPaletteItem = {
  id: string;
  title: string;
  key?: string;
  description?: string;
  current?: boolean;
  archived?: boolean;
  disabled?: boolean;
  icon?: IconProps["icon"];
  leading?: ReactNode;
  titleEnd?: ReactNode;
  trailing?: ReactNode;
  keywords?: readonly string[];
  page?: CommandPalettePage;
  /** A row that opens the rest of its group, left out of result counts. */
  more?: boolean;
};

export type CommandPaletteGroup = {
  id: string;
  label?: string;
  items: readonly CommandPaletteItem[];
  commands?: boolean;
};

export type CommandPalettePage = {
  label: string;
  placeholder: string;
  groups: readonly CommandPaletteGroup[];
  emptyMessage?: string;
};

type RankedGroup = CommandPaletteGroup & {
  originalCount?: number;
  sourceLabel?: string;
};

function groupBestMatch(
  groups: readonly CommandPaletteGroup[],
  queryKey: string,
  bestLabel: string,
  alsoLabel: string,
): {
  groups: readonly RankedGroup[];
  headingBefore?: string;
  alsoAfterFirst?: boolean;
} {
  const candidates = groups.flatMap((group) =>
    group.commands
      ? []
      : group.items
          .filter((item) => !item.more)
          .map((item) => ({ item, groupLabel: group.label })),
  );
  if (!candidates.length) return { groups };
  const exactCurrent = queryKey
    ? candidates.find(
        ({ item }) =>
          item.current &&
          item.key != null &&
          parseCompleteKey(item.key) === queryKey,
      )
    : undefined;
  const exactAny = queryKey
    ? candidates.find(
        ({ item }) =>
          item.key != null && parseCompleteKey(item.key) === queryKey,
      )
    : undefined;
  const best =
    exactCurrent ??
    exactAny ??
    candidates.find(({ item }) => item.current) ??
    candidates[0];
  if (!best) return { groups };
  const rest: RankedGroup[] = groups
    .map((group) => ({
      ...group,
      originalCount: group.items.filter((item) => !item.more).length,
      items: group.items.filter((item) => item.id !== best.item.id),
    }))
    .filter((group) => group.items.length > 0);
  return {
    groups: [
      {
        id: "best-match",
        label: bestLabel,
        sourceLabel: best.groupLabel,
        items: [best.item],
      },
      ...rest,
    ],
    headingBefore: rest.length ? alsoLabel : undefined,
    alsoAfterFirst: rest.length > 0,
  };
}

export interface CommandPaletteLabels {
  cancel: string;
  tryAgain: string;
  results: string;
  resultCount: (count: number) => string;
  archived: string;
  /** The footer's key hints. */
  move: string;
  open: string;
  close: string;
}

export type CommandPaletteProps = {
  open?: boolean;
  defaultOpen?: boolean;
  onOpenChange?: (open: boolean) => void;
  trigger?: ReactElement<Record<string, unknown>>;
  mode?: "key" | "named";
  presentation?: "auto" | "desktop" | "phone";
  shortcuts?: boolean;
  slashShortcut?: boolean;
  label?: string;
  placeholder: string;
  initialQuery?: string;
  recent?: readonly CommandPaletteItem[];
  recentLabel?: string;
  groups?: readonly CommandPaletteGroup[];
  /** Results the caller already matched, shown unfiltered before `groups` while a query is typed. */
  found?: readonly CommandPaletteGroup[];
  /** No answer for `found` yet, so nothing says there is no match. */
  pending?: boolean;
  /** Reports the typed query, and "" on close. */
  onQueryChange?: (query: string) => void;
  emptyMessage: string;
  keyHint?: string;
  /** Set while a search has failed: offers to repeat it. */
  onRetry?: () => void;
  sectionSearch?: { label: string; onSelect: (query: string) => void };
  onSelect?: (item: CommandPaletteItem) => void;
  /** Replaces the built-in English controls, counts and key hints. */
  labels?: Partial<CommandPaletteLabels>;
};

const phoneQuery = "(width < 640px)";
const getPhoneLayout = () => window.matchMedia(phoneQuery).matches;
const getServerLayout = () => false;

function subscribeToLayout(onChange: () => void) {
  const media = window.matchMedia(phoneQuery);
  media.addEventListener("change", onChange);
  return () => {
    media.removeEventListener("change", onChange);
  };
}

export function CommandPalette({
  open,
  defaultOpen,
  onOpenChange,
  trigger,
  mode = "key",
  presentation = "auto",
  shortcuts = true,
  slashShortcut = true,
  label,
  ...body
}: CommandPaletteProps) {
  const t = useTranslations();
  const resolvedLabel = label ?? t("ui.primitives.commandPalette.search");
  const [controller] = useState(() => createDialogController());
  const input = useRef<HTMLInputElement>(null);
  const phone = useSyncExternalStore(
    subscribeToLayout,
    getPhoneLayout,
    getServerLayout,
  );
  const layout =
    presentation === "auto" ? (phone ? "phone" : "desktop") : presentation;

  useEffect(() => {
    if (!shortcuts) return;

    function handleShortcut(event: KeyboardEvent) {
      if (
        event.defaultPrevented ||
        event.isComposing ||
        event.altKey ||
        event.repeat
      )
        return;
      const modK =
        (event.metaKey || event.ctrlKey) &&
        !event.shiftKey &&
        event.key.toLowerCase() === "k";
      const target = event.composedPath()[0];
      const editable =
        target instanceof HTMLElement &&
        (target.isContentEditable ||
          !!target.closest('input, textarea, select, [role="textbox"]'));
      const slash =
        slashShortcut &&
        !editable &&
        !event.metaKey &&
        !event.ctrlKey &&
        !event.shiftKey &&
        event.key === "/";
      if (!modK && !slash) return;

      event.preventDefault();
      if (controller.isOpen()) {
        if (modK) controller.close({ reason: "shortcut", event });
        return;
      }
      controller.setOpen(true, { reason: "shortcut", event });
    }

    document.addEventListener("keydown", handleShortcut);
    return () => {
      document.removeEventListener("keydown", handleShortcut);
    };
  }, [controller, shortcuts, slashShortcut]);

  return (
    <Dialog
      controller={controller}
      open={open}
      defaultOpen={defaultOpen}
      onOpenChange={onOpenChange}
      presentation="dialog"
      modal={layout !== "phone"}
      closeOnOutsidePress
    >
      {trigger && (
        <DialogTrigger
          render={trigger}
          aria-keyshortcuts={
            shortcuts
              ? `Meta+K Control+K${slashShortcut ? " /" : ""}`
              : undefined
          }
        />
      )}
      <DialogBackdrop className={styles.backdrop} data-layout={layout} />
      <DialogContent
        className={styles.content}
        data-layout={layout}
        data-variant={mode}
        initialFocus={() => input.current}
        onFocus={(event) => {
          // Dialog normally leaves the touch keyboard closed. This view opens to search.
          if (event.target === event.currentTarget) {
            input.current?.focus({ preventScroll: true });
          }
        }}
        onKeyDownCapture={(event) => {
          if (event.key === "Escape" && !event.nativeEvent.isComposing) {
            event.preventDefault();
            event.stopPropagation();
            controller.close({
              reason: "escape-key",
              event: event.nativeEvent,
            });
          }
        }}
      >
        <DialogTitle
          className={
            layout === "phone" ? styles.phoneTitleHidden : styles.title
          }
        >
          {resolvedLabel}
        </DialogTitle>
        <PaletteBody
          {...body}
          label={resolvedLabel}
          mode={mode}
          phone={layout === "phone"}
          input={input}
          close={() => controller.close()}
        />
      </DialogContent>
    </Dialog>
  );
}

function PaletteBody({
  mode,
  label,
  placeholder,
  initialQuery = "",
  recent = [],
  recentLabel,
  groups = [],
  found,
  pending = false,
  onQueryChange,
  emptyMessage,
  keyHint,
  onRetry,
  sectionSearch,
  onSelect,
  labels,
  phone,
  input,
  close,
}: Omit<CommandPaletteProps, "mode"> & {
  mode: NonNullable<CommandPaletteProps["mode"]>;
  phone: boolean;
  input: RefObject<HTMLInputElement | null>;
  close: () => void;
}) {
  const t = useTranslations();
  const formats = useFormats();
  const resolvedRecentLabel =
    recentLabel ?? t("ui.primitives.commandPalette.openedLately");
  const defaultLabels: CommandPaletteLabels = {
    cancel: t("ui.primitives.commandPalette.cancel"),
    tryAgain: t("ui.primitives.commandPalette.tryAgain"),
    results: t("ui.primitives.commandPalette.results"),
    resultCount: (count) =>
      t("ui.primitives.commandPalette.resultCount", {
        count,
        formatted: formats.number(count),
      }),
    archived: t("ui.primitives.commandPalette.archived"),
    move: t("ui.primitives.commandPalette.move"),
    open: t("ui.primitives.commandPalette.open"),
    close: t("ui.primitives.commandPalette.close"),
  };
  const text = { ...defaultLabels, ...labels };
  const [query, setQuery] = useState(initialQuery);
  const [page, setPage] = useState<CommandPalettePage>();
  const list = useRef<HTMLDivElement>(null);
  const firstAction = useRef<HTMLButtonElement>(null);
  const keyMode = mode === "key" && !page;
  const trimmedQuery = query.trim();
  const hasQuery = !!trimmedQuery;
  const queryKey = parseCompleteKey(trimmedQuery);
  const showKeys = !!queryKey || isPartialKey(trimmedQuery);
  const matches = keyMode && hasQuery ? searchKey(groups, query) : undefined;
  const showCounts = !keyMode && hasQuery && !page;
  const matched = hasQuery && !page ? (found ?? []) : [];
  const rawVisible: readonly CommandPaletteGroup[] = page
    ? hasQuery
      ? searchNames(page.groups, query)
      : page.groups
    : hasQuery
      ? [...matched, ...(matches?.groups ?? searchNames(groups, query))]
      : [
          ...(recent.length
            ? [{ id: "recent", label: resolvedRecentLabel, items: recent }]
            : []),
          ...(keyMode ? [] : groups.filter((group) => group.commands)),
        ];
  const ranked: {
    groups: readonly RankedGroup[];
    headingBefore?: string;
    alsoAfterFirst?: boolean;
  } =
    hasQuery && !page && matched.length > 0
      ? groupBestMatch(
          rawVisible,
          queryKey,
          t("ui.primitives.commandPalette.bestMatch"),
          t("ui.primitives.commandPalette.alsoFound"),
        )
      : { groups: rawVisible };
  const visible = ranked.groups;
  const items = visible.flatMap((group) => group.items);
  const results = items.filter((item) => !item.more).length;
  const incomplete =
    keyHint &&
    (matches?.incomplete ||
      (keyMode && found !== undefined && isPartialKey(trimmedQuery)));

  // Keys alone can't find part of one, so nothing is asked until it is whole.
  const asked = (next: string) =>
    mode === "key" && isPartialKey(next) ? "" : next.trim();
  const reportQuery = useEffectEvent((next: string) => onQueryChange?.(next));
  const reportFirst = useEffectEvent(() => onQueryChange?.(asked(query)));
  useEffect(() => {
    reportFirst();
    return () => {
      reportQuery("");
    };
  }, []);

  function changeQuery(next: string, shown = page) {
    setQuery(next);
    onQueryChange?.(shown ? "" : asked(next));
    if (list.current) list.current.scrollTop = 0;
  }

  const retry = !page && onRetry && (
    <Button
      ref={firstAction}
      size="sm"
      className={styles.action}
      onClick={() => {
        // The button leaves with the failure; focus stays on the field.
        input.current?.focus({ preventScroll: true });
        onRetry();
      }}
    >
      {text.tryAgain}
    </Button>
  );

  return (
    <Command
      className={styles.command}
      filter={false}
      query={query}
      onQueryChange={(next) => {
        changeQuery(next);
      }}
      announcement={(change) => {
        if (change.type !== "results" || !change.query.trim()) return undefined;
        // The empty state says no matches, a failure and the key hint itself.
        if (change.count === 0) return null;
        // The footer's live count is hidden on a phone, and it leaves "More" rows out.
        return phone ? text.resultCount(results) : null;
      }}
      onAction={(id) => {
        const item = items.find((entry) => entry.id === id);
        if (item?.page) {
          setPage(item.page);
          changeQuery("", item.page);
        } else if (item) {
          close();
          onSelect?.(item);
        }
      }}
    >
      {phone && (
        <div className={styles.phoneHeader}>
          <DialogClose
            className={styles.back}
            aria-label={t("ui.primitives.commandPalette.back")}
          >
            <Icon icon={ArrowLeft} size="md" />
          </DialogClose>
          <span className={styles.phoneHeading}>{label}</span>
        </div>
      )}
      <div className={styles.bar}>
        <label className={styles.field}>
          <Icon icon={Search} className={styles.searchIcon} />
          {page && <Tag>{page.label}</Tag>}
          <CommandInput
            ref={input}
            aria-label={page?.label ?? label}
            placeholder={page?.placeholder ?? placeholder}
            autoComplete="off"
            autoCapitalize={keyMode ? "characters" : "off"}
            spellCheck={false}
            enterKeyHint="search"
            onKeyDownCapture={(event) => {
              if (event.nativeEvent.isComposing) return;
              if (event.key === "Backspace" && page && !query) {
                event.preventDefault();
                setPage(undefined);
              }
              if (
                event.key === "Enter" &&
                !items.length &&
                firstAction.current
              ) {
                event.preventDefault();
                firstAction.current.click();
              }
            }}
          />
        </label>
      </div>
      {items.length === 0 && (page || (hasQuery && !pending)) && (
        <CommandEmpty className={styles.empty}>
          {incomplete ? (
            <p className={styles.hint}>
              <span className={styles.iconTile}>
                <Icon icon={Keyboard} />
              </span>
              {keyHint}
            </p>
          ) : (
            <div className={styles.noMatches}>
              {page || onRetry ? (
                <p>{page?.emptyMessage ?? emptyMessage}</p>
              ) : (
                <>
                  <p className={styles.noMatchesTitle}>
                    {t("ui.primitives.commandPalette.nothingFoundFor", {
                      query: trimmedQuery,
                    })}
                  </p>
                  <p className={styles.noMatchesDetail}>
                    {t("ui.primitives.commandPalette.tryAnotherWord")}
                  </p>
                </>
              )}
              {retry}
              {!page && sectionSearch && (
                <Button
                  ref={onRetry ? undefined : firstAction}
                  size="sm"
                  className={styles.action}
                  onClick={() => {
                    const words = query.trim();
                    close();
                    sectionSearch.onSelect(words);
                  }}
                >
                  {sectionSearch.label}
                </Button>
              )}
            </div>
          )}
        </CommandEmpty>
      )}
      {items.length > 0 && hasQuery && retry && (
        <div role="status" className={styles.noMatches}>
          <p>{emptyMessage}</p>
          {retry}
        </div>
      )}
      <CommandList
        className={styles.list}
        ref={list}
        aria-label={text.results}
        render={(props) => <div {...props} aria-labelledby={undefined} />}
      >
        {visible.map((group: RankedGroup, index) => (
          <div key={group.id}>
            {ranked.alsoAfterFirst && index === 1 && ranked.headingBefore && (
              <div
                className={phone ? styles.srOnly : styles.sectionHeading}
                role="presentation"
              >
                {ranked.headingBefore}
              </div>
            )}
            {group.label ? (
              <CommandGroup className={styles.group}>
                <CommandGroupLabel
                  className={
                    phone && ranked.alsoAfterFirst
                      ? styles.srOnly
                      : ranked.alsoAfterFirst && group.id !== "best-match"
                        ? styles.srOnly
                        : styles.groupLabel
                  }
                >
                  {showCounts && group.id !== "best-match" ? (
                    <>
                      <span aria-hidden="true">{group.label}</span>
                      <span className={styles.groupCount} aria-hidden="true">
                        {formats.number(
                          group.originalCount ??
                            group.items.filter((item) => !item.more).length,
                        )}
                      </span>
                      <VisuallyHidden>
                        {t("ui.primitives.commandPalette.groupResults", {
                          label: group.label,
                          count: text.resultCount(
                            group.originalCount ??
                              group.items.filter((item) => !item.more).length,
                          ),
                        })}
                      </VisuallyHidden>
                    </>
                  ) : (
                    group.label
                  )}
                </CommandGroupLabel>
                {group.items.map((item) => (
                  <PaletteItem
                    key={item.id}
                    item={item}
                    sourceLabel={
                      group.id === "best-match" ? group.sourceLabel : undefined
                    }
                    archivedLabel={text.archived}
                    showKey={showKeys}
                    phone={phone}
                    hideDescription={phone && Boolean(ranked.alsoAfterFirst)}
                  />
                ))}
              </CommandGroup>
            ) : (
              group.items.map((item) => (
                <PaletteItem
                  key={item.id}
                  item={item}
                  archivedLabel={text.archived}
                  showKey={showKeys}
                  phone={phone}
                  hideDescription={phone && Boolean(ranked.alsoAfterFirst)}
                />
              ))
            )}
          </div>
        ))}
      </CommandList>
      <VisuallyHidden aria-live="polite" aria-atomic="true">
        {hasQuery && results > 0 ? text.resultCount(results) : null}
      </VisuallyHidden>
    </Command>
  );
}

function PaletteItem({
  item,
  sourceLabel,
  archivedLabel,
  showKey,
  phone,
  hideDescription,
}: {
  item: CommandPaletteItem;
  sourceLabel?: string;
  archivedLabel: string;
  showKey: boolean;
  phone: boolean;
  hideDescription?: boolean;
}) {
  return (
    <CommandItem
      className={styles.item}
      value={item.id}
      disabled={item.disabled}
      title={hideDescription && item.description ? item.description : undefined}
    >
      {item.leading ??
        (item.icon && (
          <CommandItemIcon className={styles.iconTile}>
            <Icon icon={item.icon} />
          </CommandItemIcon>
        ))}
      <span className={styles.text}>
        <span className={styles.titleLine}>
          {sourceLabel && <VisuallyHidden>{sourceLabel}: </VisuallyHidden>}
          {showKey && item.key && (
            <span className={styles.key}>{item.key}</span>
          )}
          <span className={styles.itemTitle}>{item.title}</span>
          {item.titleEnd}
        </span>
        {item.description && (
          <span
            className={hideDescription ? styles.srOnly : styles.description}
          >
            {item.description}
          </span>
        )}
      </span>
      {(item.trailing || item.archived) && (
        <span className={styles.trailing}>
          {item.trailing && (
            <span
              className={styles.trailingText}
              title={
                typeof item.trailing === "string" ? item.trailing : undefined
              }
            >
              {item.trailing}
            </span>
          )}
          {item.archived && <Tag>{archivedLabel}</Tag>}
        </span>
      )}
      {phone && (
        <Icon icon={ChevronRight} size="sm" className={styles.phoneChevron} />
      )}
    </CommandItem>
  );
}
