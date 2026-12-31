"use client";

import { MenuCheckboxItem } from "@ui-sdk/react/menu";
import { ChevronDown, ListFilter, Search, X } from "lucide-react";
import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { useTranslations } from "#translator";
import { useFormats } from "../../format";
import { Icon } from "../../icon";
import { Button } from "../../primitives/button";
import { Checkbox, CheckboxIndicator } from "../../primitives/checkbox";
import { IconButton } from "../../primitives/icon-button";
import { Input } from "../../primitives/input";
import { Kbd } from "../../primitives/kbd";
import {
  Menu,
  MenuContent,
  MenuGroup,
  MenuGroupLabel,
  MenuItem,
  MenuItemIndicator,
  MenuSeparator,
  MenuTrigger,
} from "../../primitives/menu";
import { ChoiceChip, ToggleChips } from "../../primitives/toggle-chips";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { cx } from "../../styles/cx";
import { InlineOverflow } from "../../styles/inline-overflow";
import { observeBlockScrollEdges } from "../../styles/scroll-edges";
import {
  PhoneSheet,
  PhoneSheetAction,
  PhoneSheetContent,
  PhoneSheetTrigger,
} from "../phone-sheet";
import { FindMenu, type FilterFind, type FilterOption } from "./find";
import styles from "./filter-bar.module.css";

export type FilterSelections = Readonly<Record<string, readonly string[]>>;

export type FilterField = {
  id: string;
  label: string;
  triggerLabel?: string;
  /** Holds one value; choosing another replaces it. */
  single?: boolean;
  /** Other field IDs cleared when an option is selected. */
  clears?: readonly string[];
  options: readonly FilterOption[];
  optionsFor?: (draft: FilterSelections) => readonly FilterOption[];
  /** Finds a `single` field's options by typing; `options` then holds only the chosen one. The staged sheet doesn't search. */
  find?: FilterFind;
};

export type FilterSearch = {
  label: string;
  value: string;
  onChange: (value: string) => void;
};

export interface FilterBarLabels {
  /** The bar's accessible name, and the staged trigger and sheet title. */
  filters: string;
  /** A result count with its noun, such as "12 tasks". */
  results: (count: number) => string;
  /** Announced after a change, given the `results` text. */
  shown: (results: string) => string;
  /** Announced after a change when the bar has no result count. */
  changed: string;
  cleared: string;
  clearAll: string;
  /** Names a field's remove button, given the field label. */
  removeField: (field: string) => string;
  /** Names a staged chip's remove button, given its caption. */
  removeSelection: (caption: string) => string;
  /** Heads the staged sheet's applied selections. */
  selected: string;
  /** The staged apply button, given the `results` text. */
  show: (results: string) => string;
  /** The staged apply button when the bar has no result count. */
  apply: string;
  /** The disabled staged apply button when nothing matches. */
  noMatches: string;
}

type SharedProps = {
  className?: string;
  fields: readonly FilterField[];
  value: FilterSelections;
  onValueChange: (value: FilterSelections) => void;
  labels?: Partial<FilterBarLabels>;
  /** A field's menu, or the staged sheet, opened or closed. */
  onOpenChange?: (open: boolean) => void;
};

type InlineProps = SharedProps & {
  variant?: "inline";
  search?: FilterSearch;
  /** Other list controls, drawn before Clear all. */
  children?: ReactNode;
  getResultCount?: (value: FilterSelections) => number;
};

type StagedProps = SharedProps & {
  variant: "staged";
  /** Applied fields shown as removable chips without an option section. */
  selectionOnlyFields?: readonly FilterField[];
  /** Visible trigger label. An empty label uses the filter name on an icon button. */
  triggerLabel?: string;
  defaultOpen?: boolean;
  /** Count results for the current draft, including any search applied by the caller. */
  getResultCount?: (value: FilterSelections) => number;
};

type MenuProps = SharedProps & {
  variant: "menu";
  triggerLabel?: string;
  clearInMenu?: boolean;
  getResultCount?: (value: FilterSelections) => number;
};

export type FilterBarProps = InlineProps | StagedProps | MenuProps;

function selectionCount(value: FilterSelections) {
  return Object.values(value).reduce((sum, values) => sum + values.length, 0);
}

function select(
  value: FilterSelections,
  { id, single, clears }: FilterField,
  option: string,
  checked: boolean,
): FilterSelections {
  const remaining =
    checked && clears
      ? Object.fromEntries(
          Object.entries(value).filter(
            ([fieldId]) => !clears.includes(fieldId),
          ),
        )
      : value;
  if (single) return { ...remaining, [id]: checked ? [option] : [] };

  const selected = value[id] ?? [];
  return {
    ...remaining,
    [id]: checked
      ? [...selected, option]
      : selected.filter((entry) => entry !== option),
  };
}

function optionLabel(field: FilterField, value: string) {
  return field.options.find((option) => option.value === value)?.label ?? value;
}

function InlineField({
  field,
  value,
  onChange,
  onClear,
  removeLabel,
  onOpenChange,
}: {
  field: FilterField;
  value: readonly string[];
  onChange: (option: string, checked: boolean) => void;
  onClear: () => void;
  removeLabel: string;
  onOpenChange?: (open: boolean) => void;
}) {
  const t = useTranslations();
  const { number } = useFormats();
  const trigger = useRef<HTMLButtonElement>(null);
  const active = value.length > 0;
  const first = value[0];
  const valueTag = { v: (chunks: ReactNode) => <bdi>{chunks}</bdi> };
  const caption =
    first === undefined
      ? (field.triggerLabel ?? field.label)
      : value.length > 1
        ? t.rich("ui.patterns.filterBar.labelValueMore", {
            label: field.label,
            value: optionLabel(field, first),
            count: number(value.length - 1, { useGrouping: false }),
            ...valueTag,
          })
        : t.rich("ui.patterns.filterBar.labelValue", {
            label: field.label,
            value: optionLabel(field, first),
            ...valueTag,
          });
  const button = (
    <Button
      ref={trigger}
      size="sm"
      trailingIcon={active ? undefined : ChevronDown}
      className={styles.trigger}
    />
  );
  const captionText = (
    <InlineOverflow as="span" className={styles.caption} scrollFromControl>
      {caption}
    </InlineOverflow>
  );
  return (
    <div className={styles.field} data-active={active ? "" : undefined}>
      {field.find ? (
        <FindMenu
          label={field.label}
          find={field.find}
          chosen={
            first === undefined
              ? undefined
              : { value: first, label: optionLabel(field, first) }
          }
          onChoose={(option) => {
            onChange(option, true);
          }}
          onOpenChange={onOpenChange}
          trigger={button}
        >
          {captionText}
        </FindMenu>
      ) : (
        <Menu presentation="popover" onOpenChange={onOpenChange}>
          <MenuTrigger render={button}>{captionText}</MenuTrigger>
          <MenuContent aria-label={field.label} className={styles.menu}>
            <MenuGroup>
              {field.triggerLabel && (
                <MenuGroupLabel>{field.label}</MenuGroupLabel>
              )}
              {field.options.map(({ value: option, label = option, count }) => (
                <MenuCheckboxItem
                  className={styles.option}
                  value={option}
                  key={option}
                  label={label}
                  checked={value.includes(option)}
                  disabled={count === 0 && !value.includes(option)}
                  closeOnSelect={false}
                  onCheckedChange={(checked) => {
                    onChange(option, checked);
                  }}
                >
                  <span className={styles.optionLabel}>{label}</span>
                  {count !== undefined && (
                    <span className={styles.count}>{number(count)}</span>
                  )}
                  <MenuItemIndicator keepMounted />
                </MenuCheckboxItem>
              ))}
            </MenuGroup>
          </MenuContent>
        </Menu>
      )}
      {active && (
        <IconButton
          size="sm"
          icon={X}
          className={styles.remove}
          label={removeLabel}
          onClick={() => {
            trigger.current?.focus();
            onClear();
          }}
        />
      )}
    </div>
  );
}

function useLabels(custom?: Partial<FilterBarLabels>): FilterBarLabels {
  const t = useTranslations();
  const { number } = useFormats();
  return {
    filters: t("ui.patterns.filterBar.filters"),
    results: (count) =>
      t("ui.patterns.filterBar.results", { count, formatted: number(count) }),
    shown: (results) => t("ui.patterns.filterBar.shown", { results }),
    changed: t("ui.patterns.filterBar.changed"),
    cleared: t("ui.patterns.filterBar.cleared"),
    clearAll: t("ui.patterns.filterBar.clearAll"),
    removeField: (field) => t("ui.patterns.filterBar.removeField", { field }),
    removeSelection: (caption) =>
      t("ui.patterns.filterBar.removeSelection", { caption }),
    selected: t("ui.patterns.filterBar.selected"),
    show: (results) => t("ui.patterns.filterBar.show", { results }),
    apply: t("ui.patterns.filterBar.apply"),
    noMatches: t("ui.patterns.filterBar.noMatches"),
    ...custom,
  };
}

function InlineFilterBar({
  className,
  fields,
  value,
  onValueChange,
  search,
  getResultCount,
  labels: customLabels,
  children,
  onOpenChange,
}: InlineProps) {
  const labels = useLabels(customLabels);
  const input = useRef<HTMLInputElement>(null);
  const [announcement, setAnnouncement] = useState("");
  const hasSearch = search !== undefined;
  const showClearAll =
    (selectionCount(value) > 0 || Boolean(search?.value)) &&
    getResultCount?.(value) !== 0;

  useEffect(() => {
    if (!hasSearch) return;
    function shortcut(event: KeyboardEvent) {
      if (
        event.key === "/" &&
        !event.defaultPrevented &&
        !event.altKey &&
        !event.ctrlKey &&
        !event.metaKey &&
        !(
          event.target instanceof HTMLElement &&
          event.target.closest(
            "input, textarea, select, [contenteditable], [role='dialog'], [role='menu']",
          )
        ) &&
        input.current?.getClientRects().length
      ) {
        event.preventDefault();
        input.current.focus();
      }
    }
    // Capture runs before the CommandPalette's document listener claims `/`.
    window.addEventListener("keydown", shortcut, true);
    return () => {
      window.removeEventListener("keydown", shortcut, true);
    };
  }, [hasSearch]);

  function update(next: FilterSelections) {
    onValueChange(next);
    setAnnouncement(
      getResultCount
        ? labels.shown(labels.results(getResultCount(next)))
        : labels.changed,
    );
  }

  return (
    <div
      className={cx(styles.bar, className)}
      data-variant="inline"
      role="group"
      aria-label={labels.filters}
    >
      {search && (
        <div className={styles.search}>
          <Icon icon={Search} className={styles.searchIcon} />
          <Input
            dir="auto"
            ref={input}
            type="search"
            autoComplete="off"
            placeholder={search.label}
            aria-label={search.label}
            aria-keyshortcuts="/"
            value={search.value}
            onChange={(event) => {
              search.onChange(event.currentTarget.value);
            }}
          />
          <Kbd className={styles.shortcut} aria-hidden="true" hideOnTouch>
            /
          </Kbd>
        </div>
      )}
      {fields.map((field) => (
        <InlineField
          key={field.id}
          field={field}
          value={value[field.id] ?? []}
          onChange={(option, checked) => {
            update(select(value, field, option, checked));
          }}
          onClear={() => {
            update({ ...value, [field.id]: [] });
          }}
          removeLabel={labels.removeField(field.label)}
          onOpenChange={onOpenChange}
        />
      ))}
      {children}
      {showClearAll && (
        <button
          className={styles.clear}
          type="button"
          onClick={(event) => {
            const fallback =
              event.currentTarget.parentElement?.querySelector("button");
            (
              input.current ??
              (fallback !== event.currentTarget ? fallback : null)
            )?.focus();
            search?.onChange("");
            onValueChange({});
            setAnnouncement(labels.cleared);
          }}
        >
          {labels.clearAll}
        </button>
      )}
      <VisuallyHidden role="status">{announcement}</VisuallyHidden>
    </div>
  );
}

function StagedFilterBar({
  className,
  fields,
  selectionOnlyFields = [],
  value,
  onValueChange,
  labels: customLabels,
  triggerLabel,
  defaultOpen = false,
  onOpenChange,
  getResultCount,
}: StagedProps) {
  const t = useTranslations();
  const labels = useLabels(customLabels);
  const { number } = useFormats();
  const resolvedTriggerLabel = triggerLabel ?? labels.filters;
  const [open, setOpen] = useState(defaultOpen);
  const [draft, setDraft] = useState(value);
  const matches = getResultCount?.(draft);
  const active = selectionCount(value);
  const draftFields = fields.map((field) => ({
    ...field,
    options: field.optionsFor?.(draft) ?? field.options,
  }));
  const valueTag = { v: (chunks: ReactNode) => <bdi>{chunks}</bdi> };
  const selected = [...draftFields, ...selectionOnlyFields].flatMap((field) =>
    (draft[field.id] ?? []).map((option) => {
      const valueLabel = optionLabel(field, option);
      return {
        field,
        option,
        caption: t.rich("ui.patterns.filterBar.labelValue", {
          label: field.label,
          value: valueLabel,
          ...valueTag,
        }),
        plainCaption: t("ui.patterns.filterBar.labelValueText", {
          label: field.label,
          value: `\u2068${valueLabel}\u2069`,
        }),
      };
    }),
  );

  return (
    <PhoneSheet
      open={open}
      onOpenChange={(next) => {
        if (next) setDraft(value);
        setOpen(next);
        onOpenChange?.(next);
      }}
    >
      {resolvedTriggerLabel ? (
        <PhoneSheetTrigger
          className={cx(styles.sheetTrigger, className)}
          data-variant="staged"
          render={<Button size="md" leadingIcon={ListFilter} />}
        >
          {active
            ? `${resolvedTriggerLabel} · ${number(active, { useGrouping: false })}`
            : resolvedTriggerLabel}
        </PhoneSheetTrigger>
      ) : (
        <PhoneSheetTrigger
          className={cx(styles.sheetTrigger, className)}
          data-variant="staged"
          render={
            <IconButton
              icon={ListFilter}
              size="md"
              label={
                active
                  ? `${labels.filters} · ${number(active, { useGrouping: false })}`
                  : labels.filters
              }
            />
          }
        />
      )}
      <PhoneSheetContent
        className={styles.sheet}
        variant="question"
        title={labels.filters}
        initialFocus="content"
        detail={
          <>
            {selected.length > 0 && (
              <fieldset className={styles.section}>
                <legend>{labels.selected}</legend>
                <div className={styles.chips}>
                  {selected.map(({ field, option, caption, plainCaption }) => (
                    <span
                      className={styles.chip}
                      key={`${String(field.id.length)}:${field.id}${option}`}
                    >
                      <InlineOverflow as="span" className={styles.caption}>
                        {caption}
                      </InlineOverflow>
                      <IconButton
                        size="sm"
                        icon={X}
                        className={styles.remove}
                        label={labels.removeSelection(plainCaption)}
                        onClick={(event) => {
                          const chip = event.currentTarget.parentElement;
                          const next =
                            chip?.nextElementSibling ??
                            chip?.previousElementSibling;
                          const target =
                            next?.querySelector("button") ??
                            chip
                              ?.closest("[role='dialog']")
                              ?.querySelector(
                                ":is([role='checkbox'], [aria-pressed]):not(:disabled)",
                              );
                          if (target instanceof HTMLElement) target.focus();
                          setDraft((current) =>
                            select(current, field, option, false),
                          );
                        }}
                      />
                    </span>
                  ))}
                </div>
              </fieldset>
            )}
            {draftFields.map((field) => (
              <fieldset key={field.id} className={styles.section}>
                <legend>{field.label}</legend>
                {field.single ? (
                  <ToggleChips className={styles.choices}>
                    {field.options.map(
                      ({ value: option, label = option, count }) => (
                        <ChoiceChip
                          key={option}
                          count={
                            count === undefined ? undefined : number(count)
                          }
                          disabled={count === 0}
                          pressed={draft[field.id]?.includes(option) ?? false}
                          onPressedChange={(pressed) => {
                            setDraft((current) =>
                              select(current, field, option, pressed),
                            );
                          }}
                        >
                          {label}
                        </ChoiceChip>
                      ),
                    )}
                  </ToggleChips>
                ) : (
                  field.options.map(
                    ({ value: option, label = option, count }) => (
                      <label
                        key={option}
                        className={styles.choice}
                        data-disabled={count === 0 ? "" : undefined}
                      >
                        <Checkbox
                          className={styles.checkbox}
                          checked={draft[field.id]?.includes(option) ?? false}
                          disabled={count === 0}
                          onCheckedChange={(checked) => {
                            setDraft((current) =>
                              select(current, field, option, checked === true),
                            );
                          }}
                        >
                          <CheckboxIndicator />
                        </Checkbox>
                        <span className={styles.optionLabel}>{label}</span>
                        {count !== undefined && (
                          <span className={styles.count}>{number(count)}</span>
                        )}
                      </label>
                    ),
                  )
                )}
              </fieldset>
            ))}
          </>
        }
      >
        <PhoneSheetAction
          variant="primary"
          disabled={matches === 0}
          onClick={() => {
            onValueChange(draft);
          }}
        >
          {matches === undefined
            ? labels.apply
            : matches === 0
              ? labels.noMatches
              : labels.show(labels.results(matches))}
        </PhoneSheetAction>
        <Button
          size="touch"
          variant="ghost"
          onClick={() => {
            setDraft({});
          }}
        >
          {labels.clearAll}
        </Button>
      </PhoneSheetContent>
    </PhoneSheet>
  );
}

function MenuFilterBar({
  className,
  fields,
  value,
  onValueChange,
  getResultCount,
  triggerLabel,
  clearInMenu,
  labels: customLabels,
  onOpenChange,
}: MenuProps) {
  const labels = useLabels(customLabels);
  const { number } = useFormats();
  const [announcement, setAnnouncement] = useState("");
  const count = selectionCount(value);
  const active = count > 0;
  const label = triggerLabel ?? labels.filters;

  function update(next: FilterSelections) {
    onValueChange(next);
    setAnnouncement(
      getResultCount
        ? labels.shown(labels.results(getResultCount(next)))
        : labels.changed,
    );
  }

  const [scrollEl, setScrollEl] = useState<HTMLDivElement | null>(null);
  useLayoutEffect(() => {
    if (!scrollEl) return;
    return observeBlockScrollEdges(scrollEl);
  }, [scrollEl]);

  return (
    <div
      className={cx(styles.bar, className)}
      data-variant="menu"
      role="group"
      aria-label={labels.filters}
    >
      <Menu presentation="popover" onOpenChange={onOpenChange}>
        <MenuTrigger
          render={
            <Button
              size="sm"
              variant="secondary"
              leadingIcon={ListFilter}
              data-active={active ? "" : undefined}
              className={styles.menuTrigger}
            />
          }
        >
          {active ? `${label} ${number(count, { useGrouping: false })}` : label}
        </MenuTrigger>
        <MenuContent
          aria-label={labels.filters}
          className={cx(styles.menu, styles.menuPopover)}
        >
          <div ref={setScrollEl} className={styles.menuScroll}>
            {fields.map((field, index) => (
              <div key={field.id}>
                {index > 0 && <MenuSeparator />}
                <MenuGroup>
                  <MenuGroupLabel>{field.label}</MenuGroupLabel>
                  {field.options.map(
                    ({ value: option, label: optLabel = option, count: n }) => {
                      const checked = (value[field.id] ?? []).includes(option);
                      return (
                        <MenuCheckboxItem
                          className={styles.option}
                          value={`${field.id}:${option}`}
                          key={option}
                          label={optLabel}
                          checked={checked}
                          disabled={n === 0 && !checked}
                          closeOnSelect={false}
                          onCheckedChange={(nextChecked) => {
                            update(select(value, field, option, nextChecked));
                          }}
                        >
                          <span className={styles.optionLabel}>{optLabel}</span>
                          {n !== undefined && (
                            <span className={styles.count}>{number(n)}</span>
                          )}
                          <MenuItemIndicator keepMounted />
                        </MenuCheckboxItem>
                      );
                    },
                  )}
                </MenuGroup>
              </div>
            ))}
            {active && clearInMenu && (
              <>
                <MenuSeparator />
                <MenuItem
                  onSelect={() => {
                    update({});
                  }}
                >
                  {labels.clearAll}
                </MenuItem>
              </>
            )}
          </div>
        </MenuContent>
      </Menu>
      {active && !clearInMenu && (
        <button
          className={styles.clear}
          type="button"
          onClick={() => {
            onValueChange({});
            setAnnouncement(labels.cleared);
          }}
        >
          {labels.clearAll}
        </button>
      )}
      <VisuallyHidden role="status" aria-live="polite">
        {announcement}
      </VisuallyHidden>
    </div>
  );
}

export function FilterBar(props: FilterBarProps) {
  return props.variant === "staged" ? (
    <StagedFilterBar {...props} />
  ) : props.variant === "menu" ? (
    <MenuFilterBar {...props} />
  ) : (
    <InlineFilterBar {...props} />
  );
}
