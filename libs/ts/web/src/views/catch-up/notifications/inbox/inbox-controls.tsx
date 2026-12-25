"use client";

import { useTranslations } from "#translator";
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
import { CircleX } from "lucide-react";
import { useState } from "react";
import type { InboxFilterChoices, InboxViewProps } from "./inbox-model";
import css from "./inbox-view.module.css";

export function InboxControls({ view }: { view: InboxViewProps }) {
  const t = useTranslations();
  const {
    phone,
    tab,
    filters,
    order,
    filterChoices = [],
    failedSpaceFilter,
    onFiltersChange,
    onOrderChange,
    onRetry,
  } = view;
  const all = tab === "all";
  // On desktop, keep the cleared field so its trigger can take focus.
  const [opened, setOpened] = useState(filters);
  if (!phone) {
    const selectedFields = Object.fromEntries(
      Object.entries(filters).filter(([, values]) => values.length > 0),
    );
    if (Object.keys(selectedFields).some((id) => !opened[id]?.length)) {
      setOpened({ ...opened, ...selectedFields });
    }
  }
  const fields = filterChoices.map((field) => ({ ...field, single: true }));
  const hasOptions = ({ id, options }: InboxFilterChoices) =>
    options.length > 0 && !(failedSpaceFilter && id === "space");
  const visibleFields = phone
    ? fields.filter(hasOptions)
    : fields.filter(
        (field) =>
          field.id !== "unread" &&
          (filters[field.id]?.length ||
            opened[field.id]?.length ||
            hasOptions(field)),
      );
  const selectionOnlyFields = phone
    ? fields.filter((field) => !hasOptions(field) && filters[field.id]?.length)
    : [];
  const retry = failedSpaceFilter && (
    <Button
      className={css.filterRetry}
      size={phone ? "touch" : "sm"}
      leadingIcon={CircleX}
      onClick={() => {
        onRetry("space");
      }}
    >
      {t("web.catchUp.inbox.spaceRetry")}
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
        <SelectTrigger
          aria-label={t("web.catchUp.inbox.orderAria")}
          className={css.order}
        >
          <SelectValue>
            {order === "oldest"
              ? t("web.catchUp.inbox.orderOldest")
              : order === "space"
                ? t("web.catchUp.inbox.orderSpace")
                : order === "kind"
                  ? t("web.catchUp.inbox.orderKind")
                  : all
                    ? t("web.catchUp.inbox.orderNewest")
                    : t("web.catchUp.inbox.orderPriority")}
          </SelectValue>
        </SelectTrigger>
        <SelectContent>
          <SelectList>
            <SelectItem value="default">
              {all
                ? t("web.catchUp.inbox.orderNewest")
                : t("web.catchUp.inbox.orderPriority")}
            </SelectItem>
            <SelectItem value="oldest">
              {t("web.catchUp.inbox.orderOldest")}
            </SelectItem>
            {!all && (
              <SelectItem value="space">
                {t("web.catchUp.inbox.orderSpace")}
              </SelectItem>
            )}
            {!all && (
              <SelectItem value="kind">
                {t("web.catchUp.inbox.orderKind")}
              </SelectItem>
            )}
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
          {t("web.catchUp.inbox.unread")}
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
      {(visibleFields.length > 0 || selectionOnlyFields.length > 0) &&
        (phone ? (
          <FilterBar
            variant="staged"
            className={css.phoneFilter}
            fields={visibleFields}
            selectionOnlyFields={selectionOnlyFields}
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
    </div>
  );
}
