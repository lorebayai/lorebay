"use client";

import { Button } from "@lorebay/ui/button";
import { FilterBar } from "@lorebay/ui/filter-bar";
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
import { CircleX } from "lucide-react";
import { useState } from "react";
import type { InboxViewProps } from "./inbox-model";
import css from "./inbox-view.module.css";

export function InboxControls({ view }: { view: InboxViewProps }) {
  const {
    phone,
    tab,
    filters,
    order,
    filterChoices = [],
    head,
    failedSpaceFilter,
    status,
    onFiltersChange,
    onOrderChange,
    onRetry,
  } = view;
  const all = tab === "all";
  // An address can hold a value its list lacks; clearing it keeps the field, and so the focus.
  const [opened, setOpened] = useState(filters);
  const selectedFields = Object.fromEntries(
    Object.entries(filters).filter(([, values]) => values.length > 0),
  );
  if (Object.keys(selectedFields).some((id) => !opened[id]?.length)) {
    setOpened({ ...opened, ...selectedFields });
  }
  const fields = filterChoices
    .filter(
      ({ id, options }) =>
        filters[id]?.length ||
        opened[id]?.length ||
        (options.length > 0 && !(failedSpaceFilter && id === "space")),
    )
    .map((field) => ({ ...field, single: true }));
  const visibleFields = phone
    ? fields
    : fields.filter(({ id }) => id !== "unread");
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
  const tools = (
    <>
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
    </>
  );
  return (
    <div
      className={css.controls}
      data-phone={phone || undefined}
      data-filter-error={failedSpaceFilter || undefined}
    >
      {!phone && retry}
      {visibleFields.length > 0 &&
        (phone ? (
          <FilterBar
            variant="staged"
            className={css.phoneFilter}
            fields={visibleFields}
            value={filters}
            onValueChange={onFiltersChange}
          />
        ) : (
          <FilterBar
            fields={visibleFields}
            value={filters}
            onValueChange={onFiltersChange}
          >
            {tools}
          </FilterBar>
        ))}
      {phone && retry}
      {(phone || visibleFields.length === 0) && tools}
      {!all && head?.verbs && (
        <VerbCounts
          className={css.counts}
          phone={phone}
          loading={status === "loading"}
          counts={head.verbs}
        />
      )}
    </div>
  );
}
