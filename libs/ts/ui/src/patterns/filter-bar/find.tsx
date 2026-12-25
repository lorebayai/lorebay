"use client";

import {
  useImperativeHandle,
  useRef,
  useState,
  type ReactElement,
  type ReactNode,
  type Ref,
} from "react";
import { useTranslations } from "#translator";
import { useFormats } from "../../format";
import { Button } from "../../primitives/button";
import {
  Combobox,
  ComboboxContent,
  ComboboxInput,
  ComboboxItem,
  ComboboxList,
  ComboboxStatus,
  ComboboxTrigger,
} from "../../primitives/combobox";
import { useAsyncOptions } from "../../primitives/command-palette";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import styles from "./filter-bar.module.css";

export type FilterOption = {
  value: string;
  label?: string;
  /** Tells apart options shown under one label. */
  detail?: string;
  /** Number available before applying the current selection; omit it when the server doesn't count. */
  count?: number;
};

export type FilterFind = {
  /** Names the search field. */
  label: string;
  loading: string;
  /** Follows the options when more match than are listed. */
  more: string;
  none: (query: string) => string;
  failed: string;
  load: (
    query: string,
    signal: AbortSignal,
  ) => Promise<{ items: readonly FilterOption[]; hasMore: boolean }>;
};

/** Loads a field's options for what is typed; `immediate` loads before anyone does. */
export function useFind(find: FilterFind, immediate = false) {
  const [typed, setTyped] = useState("");
  const options = useAsyncOptions<FilterOption>(
    async (query, { signal }) => {
      const { items, hasMore } = await find.load(query.trim(), signal);
      return { items: [...items], hasMore };
    },
    { immediate },
  );
  // The hook keeps the last items through a failure; they answer another search.
  const [stale, setStale] = useState(false);
  const failed = options.status === "error";
  if (options.status !== "loading" && stale !== failed) setStale(failed);
  return {
    ...options,
    items: stale || failed ? [] : options.items,
    typed,
    type(next: string, composing?: boolean) {
      setTyped(next);
      options.setQuery(next, { composing });
    },
  };
}

export type Find = ReturnType<typeof useFind>;

type FindSearch = Find["setQuery"];

/** What the search says under its options, read out when it changes. */
export function FindNote({
  find,
  found,
  render,
}: {
  find: FilterFind;
  found: Find;
  /** The status element, a `div` outside a combobox. */
  render?: (children: ReactNode) => ReactElement;
}) {
  const t = useTranslations();
  const { number } = useFormats();
  const { status, items, hasMore } = found;
  const query = found.query.trim();
  const count = items.length;
  const note =
    status === "error"
      ? find.failed
      : status === "loading"
        ? count === 0 && find.loading
        : count === 0
          ? query && find.none(query)
          : hasMore && find.more;
  const children = note ? (
    <span
      className={styles.note}
      data-loading={status === "loading" ? "" : undefined}
    >
      {note}
    </span>
  ) : (
    status === "idle" &&
    count > 0 && (
      <VisuallyHidden>
        {t("ui.patterns.filterBar.results", {
          count,
          formatted: number(count, { useGrouping: false }),
        })}
      </VisuallyHidden>
    )
  );
  return render ? render(children) : <div role="status">{children}</div>;
}

export function FindMenu({
  label,
  find,
  chosen,
  onChoose,
  onOpenChange,
  trigger,
  children,
}: {
  label: string;
  find: FilterFind;
  chosen: FilterOption | undefined;
  onChoose: (value: string) => void;
  onOpenChange?: (open: boolean) => void;
  trigger: ReactElement;
  children: ReactNode;
}) {
  const [anchor, setAnchor] = useState<HTMLButtonElement | null>(null);
  const [typed, setTyped] = useState("");
  const [opening, setOpening] = useState(0);
  const search = useRef<FindSearch>(null);
  return (
    <Combobox
      filter={false}
      presentation="popover"
      value={chosen?.value ?? null}
      itemToLabel={(value) =>
        (value === chosen?.value ? chosen.label : undefined) ?? value
      }
      onValueChange={(value, details) => {
        if (details.reason === "item-press" && value !== null) onChoose(value);
      }}
      query={typed}
      onQueryChange={(next, details) => {
        if (details.reason !== "input-change") return;
        setTyped(next);
        search.current?.(next, details);
      }}
      onOpenChange={(open) => {
        if (open) {
          setTyped("");
          setOpening(opening + 1);
        }
        onOpenChange?.(open);
      }}
    >
      <ComboboxTrigger
        variant="button"
        ref={setAnchor}
        className={styles.trigger}
        render={trigger}
      >
        {children}
      </ComboboxTrigger>
      <ComboboxContent anchor={anchor} aria-label={label}>
        <FindResults
          key={opening}
          ref={search}
          label={label}
          find={find}
          chosen={chosen}
        />
      </ComboboxContent>
    </Combobox>
  );
}

/** The popup's search, mounted anew for each opening; unmounting ends its load. */
function FindResults({
  ref,
  label,
  find,
  chosen,
}: {
  ref: Ref<FindSearch>;
  label: string;
  find: FilterFind;
  chosen: FilterOption | undefined;
}) {
  const t = useTranslations();
  const found = useFind(find, true);
  const { setQuery } = found;
  useImperativeHandle(ref, () => setQuery, [setQuery]);
  const [input, setInput] = useState<HTMLInputElement | null>(null);
  const [retry, setRetry] = useState<HTMLButtonElement | null>(null);
  const failed = found.status === "error";
  // The chosen one stays in reach when the first options don't hold it.
  const missing =
    chosen &&
    (failed || !found.query.trim()) &&
    !found.items.some(({ value }) => value === chosen.value);
  const rows = missing ? [chosen, ...found.items] : found.items;
  return (
    <>
      <ComboboxInput
        ref={setInput}
        autoFocus
        aria-label={find.label}
        placeholder={find.label}
        onKeyDown={(event) => {
          // The SDK treats Tab from its search as dismissal, even with a button below.
          const { key, shiftKey, altKey, ctrlKey, metaKey } = event;
          const modified = shiftKey || altKey || ctrlKey || metaKey;
          if (key !== "Tab" || modified || !retry) return;
          event.preventDefault();
          retry.focus();
        }}
      />
      <ComboboxList aria-label={label}>
        {rows.map((option) => (
          <ComboboxItem
            key={option.value}
            value={option.value}
            label={option.label ?? option.value}
            trailing={
              option.detail && (
                <span className={styles.detail}>{option.detail}</span>
              )
            }
          />
        ))}
      </ComboboxList>
      <FindNote
        find={find}
        found={found}
        render={(note) => (
          <ComboboxStatus className={styles.status}>{note}</ComboboxStatus>
        )}
      />
      {failed && (
        <Button
          ref={setRetry}
          className={styles.retry}
          variant="ghost"
          size="sm"
          onClick={() => {
            // The button leaves with the failure, so focus goes back first.
            input?.focus();
            found.reload();
          }}
        >
          {t("ui.patterns.filterBar.tryAgain")}
        </Button>
      )}
    </>
  );
}
