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
import type { InboxViewProps } from "./inbox-model";
import css from "./inbox-view.module.css";

export function InboxControls({ view }: { view: InboxViewProps }) {
  const {
    phone,
    tab,
    filters,
    order,
    filterFields = [],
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
      {fields.length > 0 &&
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
        ))}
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
