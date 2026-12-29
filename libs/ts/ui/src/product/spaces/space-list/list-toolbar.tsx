"use client";

import { useTranslations } from "#translator";
import { ListFilter } from "lucide-react";
import { useRef, useState, type ReactNode } from "react";
import { Button } from "../../../primitives/button";
import { Checkbox, CheckboxIndicator } from "../../../primitives/checkbox";
import { RadioGroup, RadioOption } from "../../../primitives/radio-group";
import { SearchField } from "../../../primitives/search-field";
import {
  FilterBar,
  FindNote,
  useFind,
  type FilterField,
  type FilterFind,
  type FilterOption,
  type FilterSelections,
} from "../../../patterns/filter-bar";
import {
  PhoneSheet,
  PhoneSheetAction,
  PhoneSheetContent,
  PhoneSheetTrigger,
} from "../../../patterns/phone-sheet";
import { SortControl, type SortOption } from "../../../patterns/sort-control";
import css from "./space-list.module.css";

type ListGrouping = { value: string; options: readonly SortOption[] };
type ListSelection = {
  filters: FilterSelections;
  sort?: string;
  grouping?: string;
};
type ApplySelection = (value: ListSelection) => void;

// More rows of one field would push the filters below it out of the sheet's reach.
const PHONE_FOUND_LIMIT = 10;

export function ListToolbar({
  phone,
  label,
  query,
  onQueryChange,
  fields,
  filters,
  onFiltersChange,
  onApply,
  grouping,
  sort,
  onSortChange,
  sortOptions,
  sortControl,
  getResultCount,
  compactFilters,
  immediatePhone,
  children,
}: {
  phone: boolean;
  label: string;
  query: string;
  onQueryChange: (value: string) => void;
  fields?: readonly FilterField[];
  filters?: FilterSelections;
  onFiltersChange?: (value: FilterSelections) => void;
  onApply?: ApplySelection;
  grouping?: ListGrouping;
  sort?: string;
  onSortChange?: (value: string) => void;
  sortOptions?: readonly SortOption[];
  sortControl?: ReactNode;
  getResultCount?: (value: FilterSelections) => number;
  compactFilters?: boolean;
  immediatePhone?: boolean;
  children?: ReactNode;
}) {
  if (phone) {
    return (
      <PhoneToolbar
        label={label}
        query={query}
        onQueryChange={onQueryChange}
        fields={fields}
        filters={filters}
        onFiltersChange={onFiltersChange}
        onApply={onApply}
        grouping={grouping}
        sort={sort}
        onSortChange={onSortChange}
        sortOptions={sortOptions}
        getResultCount={getResultCount}
        immediate={immediatePhone}
      >
        {children}
      </PhoneToolbar>
    );
  }
  const filterProps =
    fields?.length && filters && onFiltersChange
      ? { fields, value: filters, onValueChange: onFiltersChange }
      : null;
  const controls = (
    <>
      {filterProps &&
        (compactFilters && getResultCount ? (
          <FilterBar
            {...filterProps}
            variant="staged"
            getResultCount={getResultCount}
          />
        ) : (
          <FilterBar {...filterProps} getResultCount={getResultCount} />
        ))}
      {sortControl ??
        (sort && sortOptions && onSortChange && (
          <SortControl
            value={sort}
            options={sortOptions}
            onValueChange={onSortChange}
            presentation="popover"
          />
        ))}
    </>
  );
  return (
    <div className={css.listToolbar}>
      <SearchField
        className={css.listSearch}
        label={label}
        placeholder={label}
        value={query}
        onValueChange={onQueryChange}
      />
      {controls}
      {children}
    </div>
  );
}

type PhoneListToolsProps = {
  label: string;
  query: string;
  onQueryChange: (value: string) => void;
  fields?: readonly FilterField[];
  filters?: FilterSelections;
  onFiltersChange?: (value: FilterSelections) => void;
  onApply?: ApplySelection;
  grouping?: ListGrouping;
  sort?: string;
  onSortChange?: (value: string) => void;
  sortOptions?: readonly SortOption[];
  getResultCount?: (value: FilterSelections) => number;
  immediate?: boolean;
};

export function PhoneListTools(props: PhoneListToolsProps) {
  return <PhoneToolbar {...props} />;
}

function PhoneToolbar({
  label,
  query,
  onQueryChange,
  fields = [],
  filters = {},
  onFiltersChange,
  onApply,
  grouping,
  sort,
  onSortChange,
  sortOptions,
  getResultCount,
  immediate,
  children,
}: PhoneListToolsProps & { children?: ReactNode }) {
  const t = useTranslations();
  const [draft, setDraft] = useState(filters);
  const [opening, setOpening] = useState(0);
  const [order, setOrder] = useState(sort);
  const [grouped, setGrouped] = useState(grouping?.value);
  const active = Object.values(filters).reduce(
    (total, selected) => total + selected.length,
    0,
  );
  const matches = getResultCount?.(draft);
  const canOrder = Boolean(
    sort && (onApply || onSortChange) && sortOptions?.length,
  );

  function toggle(field: FilterField, value: string, checked: boolean) {
    const { clears } = field;
    const base = immediate ? filters : draft;
    const selected = base[field.id] ?? [];
    const remaining =
      checked && clears
        ? Object.fromEntries(
            Object.entries(base).filter(
              ([fieldId]) => !clears.includes(fieldId),
            ),
          )
        : base;
    const next = {
      ...remaining,
      [field.id]: checked
        ? field.single
          ? [value]
          : [...selected, value]
        : selected.filter((entry) => entry !== value),
    };
    setDraft(next);
    if (immediate) onFiltersChange?.(next);
  }

  return (
    <div className={css.phoneListTools} data-phone-list-tools="">
      <SearchField
        className={css.phoneListSearch}
        label={label}
        placeholder={t("ui.spaces.toolbar.search")}
        value={query}
        onValueChange={onQueryChange}
      />
      {(fields.length > 0 || canOrder || grouping || children) && (
        <PhoneSheet
          onOpenChange={(open) => {
            if (open) {
              setOpening(opening + 1);
              setDraft(filters);
              setOrder(sort);
              setGrouped(grouping?.value);
            }
          }}
        >
          <PhoneSheetTrigger
            render={<Button className={css.phoneFilters} size="touch" />}
          >
            <span className={css.filterCaption}>
              <ListFilter className={css.filterIcon} aria-hidden="true" />
              {active
                ? t("ui.spaces.toolbar.filtersActive", { count: active })
                : t("ui.spaces.toolbar.filters")}
            </span>
          </PhoneSheetTrigger>
          <PhoneSheetContent
            className={css.phoneFilterSheet}
            title={t("ui.spaces.toolbar.filters")}
            variant="question"
            initialFocus="content"
            detail={
              <div className={css.filterFields} data-drawer-no-drag="">
                {canOrder && (
                  <fieldset className={css.filterField}>
                    <legend>{t("ui.spaces.toolbar.order")}</legend>
                    <RadioGroup
                      aria-label={t("ui.spaces.toolbar.order")}
                      size="phone"
                      value={order}
                      onValueChange={(value) => {
                        if (typeof value === "string") setOrder(value);
                      }}
                    >
                      {sortOptions?.map(({ value, label, disabled }) => (
                        <RadioOption
                          key={value}
                          value={value}
                          label={label}
                          disabled={disabled}
                        />
                      ))}
                    </RadioGroup>
                  </fieldset>
                )}
                {grouping && (
                  <fieldset className={css.filterField}>
                    <legend>{t("ui.spaces.toolbar.groupBy")}</legend>
                    <RadioGroup
                      aria-label={t("ui.spaces.toolbar.groupBy")}
                      size="phone"
                      value={grouped}
                      onValueChange={(value) => {
                        if (typeof value === "string") setGrouped(value);
                      }}
                    >
                      {grouping.options.map(({ value, label, disabled }) => (
                        <RadioOption
                          key={value}
                          value={value}
                          label={label}
                          disabled={disabled}
                        />
                      ))}
                    </RadioGroup>
                  </fieldset>
                )}
                {children && <div data-drawer-no-drag="">{children}</div>}
                {fields.map((field) => {
                  const activeValues = immediate ? filters : draft;
                  const row = (option: FilterOption) => (
                    <OptionRow
                      key={option.value}
                      option={option}
                      checked={
                        activeValues[field.id]?.includes(option.value) ?? false
                      }
                      onCheckedChange={(checked) => {
                        toggle(field, option.value, checked);
                      }}
                    />
                  );
                  return (
                    <fieldset className={css.filterField} key={field.id}>
                      <legend>{field.label}</legend>
                      {field.find ? (
                        <FoundOptions
                          key={opening}
                          find={field.find}
                          chosen={field.options.filter(({ value }) =>
                            filters[field.id]?.includes(value),
                          )}
                          selected={draft[field.id] ?? []}
                          row={row}
                        />
                      ) : (
                        field.options.map(row)
                      )}
                    </fieldset>
                  );
                })}
              </div>
            }
          >
            {immediate ? (
              <PhoneSheetAction data-drawer-no-drag="" variant="primary">
                {t("ui.spaces.toolbar.done")}
              </PhoneSheetAction>
            ) : (
              <PhoneSheetAction
                data-drawer-no-drag=""
                variant="primary"
                disabled={matches === 0}
                onClick={() => {
                  if (onApply) {
                    onApply({ filters: draft, sort: order, grouping: grouped });
                  } else {
                    if (order !== undefined && order !== sort)
                      onSortChange?.(order);
                    if (draft !== filters) onFiltersChange?.(draft);
                  }
                }}
              >
                {matches === undefined
                  ? t("ui.spaces.toolbar.showResults")
                  : matches > 0
                    ? t("ui.spaces.toolbar.showMatchCount", { count: matches })
                    : t("ui.spaces.toolbar.noMatches")}
              </PhoneSheetAction>
            )}
            {fields.length > 0 && (
              <Button
                data-drawer-no-drag=""
                size="touch"
                variant="ghost"
                onClick={() => {
                  setDraft({});
                  if (immediate) onFiltersChange?.({});
                }}
              >
                {t("ui.spaces.toolbar.clearAll")}
              </Button>
            )}
          </PhoneSheetContent>
        </PhoneSheet>
      )}
    </div>
  );
}

function OptionRow({
  option: { value, label = value, detail, count },
  checked,
  onCheckedChange,
}: {
  option: FilterOption;
  checked: boolean;
  onCheckedChange: (checked: boolean) => void;
}) {
  return (
    <label className={css.filterOption}>
      <Checkbox
        checked={checked}
        disabled={!checked && count === 0}
        onCheckedChange={(next) => {
          onCheckedChange(next === true);
        }}
      >
        <CheckboxIndicator />
      </Checkbox>
      <span>
        {label}
        {detail && <span className={css.optionDetail}> {detail}</span>}
      </span>
      {count !== undefined && <span className={css.count}>{count}</span>}
    </label>
  );
}

/** A searching field's rows, mounted anew for each opening of the sheet. */
function FoundOptions({
  find,
  chosen,
  selected,
  row,
}: {
  find: FilterFind;
  /** The applied options, which lead until something is typed. */
  chosen: readonly FilterOption[];
  selected: readonly string[];
  row: (option: FilterOption) => ReactNode;
}) {
  const t = useTranslations();
  const found = useFind(find, true);
  const input = useRef<HTMLInputElement>(null);
  const [seen, setSeen] = useState<readonly FilterOption[]>([]);
  const failed = found.status === "error";
  const { items } = found;
  const unlisted = (option: FilterOption, list: readonly FilterOption[]) =>
    !list.some(({ value }) => value === option.value);
  // A selection stays in sight after a new search stops listing it.
  const fresh = items.filter(
    (option) => selected.includes(option.value) && unlisted(option, seen),
  );
  if (fresh.length) setSeen([...seen, ...fresh]);
  const leading =
    !failed && found.query.trim()
      ? []
      : [
          // The loaded entry has the name and, between namesakes, the username.
          ...chosen.map(
            (option) =>
              items.find(({ value }) => value === option.value) ?? option,
          ),
          ...seen.filter(
            (option) =>
              selected.includes(option.value) &&
              unlisted(option, chosen) &&
              unlisted(option, items),
          ),
        ];
  const rest = items.filter((item) => unlisted(item, leading));
  const drawn = rest.filter(
    ({ value }, index) => index < PHONE_FOUND_LIMIT || selected.includes(value),
  );
  return (
    <>
      <SearchField
        inputRef={input}
        label={find.label}
        placeholder={find.label}
        value={found.typed}
        onValueChange={(next) => {
          found.type(next);
        }}
      />
      {[...leading, ...drawn].map(row)}
      <FindNote
        find={find}
        found={{
          ...found,
          hasMore: found.hasMore || drawn.length < rest.length,
        }}
      />
      {failed && (
        <Button
          size="touch"
          variant="ghost"
          onClick={() => {
            // The button leaves with the failure, so focus goes back first.
            input.current?.focus();
            found.reload();
          }}
        >
          {t("ui.spaces.toolbar.tryAgain")}
        </Button>
      )}
    </>
  );
}
