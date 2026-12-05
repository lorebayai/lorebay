"use client";

import { Button } from "@lorebay/ui/button";
import { FilterBar, type FilterSelections } from "@lorebay/ui/filter-bar";
import {
  Menu,
  MenuCheckboxItem,
  MenuContent,
  MenuItemIndicator,
  MenuTrigger,
} from "@lorebay/ui/menu";
import {
  PhoneSheet,
  PhoneSheetAction,
  PhoneSheetContent,
  PhoneSheetTrigger,
} from "@lorebay/ui/phone-sheet";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectList,
  SelectTrigger,
  SelectValue,
} from "@lorebay/ui/select";
import { ChoiceChip } from "@lorebay/ui/toggle-chips";
import { VerbCounts } from "@lorebay/ui/verb-counts";
import { ChevronDown, CircleX } from "lucide-react";
import { useState } from "react";
import type { InboxFilterChoices, InboxViewProps } from "./inbox-model";
import css from "./inbox-view.module.css";

function ServerFilters({
  fields,
  value,
  onChange,
  phone,
}: {
  fields: readonly InboxFilterChoices[];
  value: FilterSelections;
  onChange: (value: FilterSelections) => void;
  phone: boolean;
}) {
  const [draft, setDraft] = useState(value);
  function choose(
    previous: FilterSelections,
    field: string,
    option: string,
    checked: boolean,
  ) {
    return { ...previous, [field]: checked ? [option] : [] };
  }
  if (phone)
    return (
      <PhoneSheet
        onOpenChange={(open) => {
          if (open) setDraft(value);
        }}
      >
        <PhoneSheetTrigger
          render={<Button className={css.phoneFilter} size="touch" />}
        >
          Filters
        </PhoneSheetTrigger>
        <PhoneSheetContent
          variant="question"
          title="Filters"
          initialFocus="content"
          detail={fields.map(({ id, label, options }) => (
            <fieldset key={id} className={css.phoneFilterGroup}>
              <legend className={css.phoneFilterLegend}>{label}</legend>
              <div className={css.phoneFilterOptions}>
                {options.map((option) => (
                  <ChoiceChip
                    key={option.value}
                    pressed={draft[id]?.includes(option.value) ?? false}
                    onPressedChange={(checked) => {
                      setDraft((before) =>
                        choose(before, id, option.value, checked),
                      );
                    }}
                  >
                    {option.label}
                  </ChoiceChip>
                ))}
              </div>
            </fieldset>
          ))}
        >
          <PhoneSheetAction
            variant="primary"
            onClick={() => {
              onChange(draft);
            }}
          >
            Apply filters
          </PhoneSheetAction>
          <Button
            size="touch"
            variant="ghost"
            onClick={() => {
              setDraft({});
            }}
          >
            Clear all
          </Button>
        </PhoneSheetContent>
      </PhoneSheet>
    );
  return fields
    .filter(({ id }) => id !== "unread")
    .map(({ id, label, options }) => {
      const current = value[id]?.[0];
      const currentLabel = options.find(
        (option) => option.value === current,
      )?.label;
      return (
        <Menu key={id} presentation="popover">
          <MenuTrigger render={<Button size="sm" trailingIcon={ChevronDown} />}>
            {currentLabel ? `${label}: ${currentLabel}` : label}
          </MenuTrigger>
          <MenuContent aria-label={label}>
            {options.map(({ value: option, label }) => (
              <MenuCheckboxItem
                key={option}
                value={option}
                checked={option === current}
                onCheckedChange={(checked) => {
                  onChange(choose(value, id, option, checked));
                }}
              >
                {label}
                <MenuItemIndicator />
              </MenuCheckboxItem>
            ))}
          </MenuContent>
        </Menu>
      );
    });
}

export function InboxControls({ view }: { view: InboxViewProps }) {
  const {
    phone,
    tab,
    filters,
    order,
    filterFields = [],
    filterChoices,
    filterCount,
    head,
    failedSpaceFilter,
    status,
    onFiltersChange,
    onOrderChange,
    onRetry,
  } = view;
  const all = tab === "all";
  const fields = filterFields.filter(
    ({ id }) => !(failedSpaceFilter && id === "space"),
  );
  const retry = failedSpaceFilter && (
    <Button
      className={css.filterRetry}
      size={phone ? "touch" : "sm"}
      leadingIcon={CircleX}
      onClick={() => {
        onRetry("space");
      }}
    >
      Space · Retry
    </Button>
  );
  return (
    <div
      className={css.controls}
      data-phone={phone || undefined}
      data-filter-error={failedSpaceFilter || undefined}
    >
      {!phone && retry}
      {filterChoices ? (
        <ServerFilters
          fields={filterChoices.filter(
            ({ id }) => !(failedSpaceFilter && id === "space"),
          )}
          value={filters}
          onChange={onFiltersChange}
          phone={phone}
        />
      ) : (
        fields.length > 0 &&
        (phone && filterCount ? (
          <FilterBar
            variant="staged"
            className={css.phoneFilter}
            fields={fields}
            value={filters}
            onValueChange={onFiltersChange}
            getResultCount={filterCount}
          />
        ) : (
          <FilterBar
            fields={fields.filter(({ id }) => phone || id !== "unread")}
            value={filters}
            onValueChange={(value) => {
              onFiltersChange({ ...filters, ...value });
            }}
          />
        ))
      )}
      {phone && retry}
      <Select
        value={order}
        onValueChange={(value) => {
          if (
            value === "default" ||
            value === "oldest" ||
            value === "space" ||
            value === "kind"
          )
            onOrderChange(value);
        }}
      >
        <SelectTrigger aria-label="Order" className={css.order}>
          <SelectValue>
            {order === "oldest"
              ? "Oldest first"
              : order === "space"
                ? "By space"
                : order === "kind"
                  ? "By kind"
                  : all
                    ? "Newest first"
                    : "Priority order"}
          </SelectValue>
        </SelectTrigger>
        <SelectContent>
          <SelectList>
            <SelectItem value="default">
              {all ? "Newest first" : "Priority order"}
            </SelectItem>
            <SelectItem value="oldest">Oldest first</SelectItem>
            {!all && <SelectItem value="space">By space</SelectItem>}
            {!all && <SelectItem value="kind">By kind</SelectItem>}
          </SelectList>
        </SelectContent>
      </Select>
      {!all && head?.verbs && (
        <VerbCounts
          className={css.counts}
          phone={phone}
          loading={status === "loading"}
          counts={head.verbs}
        />
      )}
      {all && !phone && (
        <ChoiceChip
          className={css.unread}
          pressed={!!filters.unread?.length}
          onPressedChange={(pressed) => {
            onFiltersChange({ ...filters, unread: pressed ? ["yes"] : [] });
          }}
        >
          Unread
        </ChoiceChip>
      )}
    </div>
  );
}
