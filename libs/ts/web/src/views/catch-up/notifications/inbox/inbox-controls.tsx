"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { DisplayMenu, type DisplayFact } from "@lorebay/ui/display-menu";
import { CircleX, MoreHorizontal } from "lucide-react";
import type { InboxViewProps } from "./inbox-model";
import css from "./inbox-view.module.css";

export type InboxDisplayChoice = {
  space: boolean;
  kind: boolean;
  age: boolean;
};

export const defaultInboxDisplay: InboxDisplayChoice = {
  space: false,
  kind: false,
  age: false,
};

export function InboxControls({
  view,
  display = defaultInboxDisplay,
  onDisplayChange,
  onMarkAllRead,
}: {
  view: InboxViewProps;
  display?: InboxDisplayChoice;
  onDisplayChange?: (next: InboxDisplayChoice) => void;
  onMarkAllRead?: () => void;
}) {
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
  const hasFilter = Object.values(filters).some((values) => values.length > 0);
  const displayChanged =
    display.space ||
    display.kind ||
    display.age ||
    hasFilter ||
    order !== "default";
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
  const menuFilters = filterChoices
    .filter(
      (field) =>
        field.id !== "unread" &&
        field.options.length > 0 &&
        !(failedSpaceFilter && field.id === "space"),
    )
    .map((field) => ({
      id: field.id,
      label: field.label,
      value: filters[field.id]?.[0] ?? "__all__",
      options: field.options.map(({ value, label }) => ({ id: value, label })),
      onChange: (value: string) => {
        onFiltersChange({
          ...filters,
          [field.id]: value === "__all__" ? [] : [value],
        });
      },
    }));
  const sortOptions = all
    ? [
        { value: "default", label: t("web.catchUp.inbox.orderNewest") },
        { value: "oldest", label: t("web.catchUp.inbox.orderOldest") },
      ]
    : [
        { value: "default", label: t("web.catchUp.inbox.orderPriority") },
        { value: "oldest", label: t("web.catchUp.inbox.orderOldest") },
        { value: "space", label: t("web.catchUp.inbox.orderSpace") },
        { value: "kind", label: t("web.catchUp.inbox.orderKind") },
      ];
  const facts: DisplayFact[] = onDisplayChange
    ? [
        {
          id: "space",
          label: t("web.catchUp.inbox.showSpace"),
          shown: display.space,
        },
        {
          id: "kind",
          label: t("web.catchUp.inbox.showKind"),
          shown: display.kind,
        },
        {
          id: "age",
          label: t("web.catchUp.inbox.showAge"),
          shown: display.age,
        },
      ]
    : [];
  if (all)
    facts.push({
      id: "unread",
      label: t("web.catchUp.inbox.unreadOnly"),
      shown: Boolean(filters.unread?.length),
    });

  return (
    <div
      className={css.controls}
      data-phone={phone || undefined}
      data-filter-error={failedSpaceFilter || undefined}
    >
      {retry}
      <DisplayMenu
        presentation={phone ? "sheet" : "popover"}
        iconOnly={phone}
        triggerIcon={phone ? MoreHorizontal : undefined}
        filters={menuFilters}
        sorts={{
          value: order,
          options: sortOptions.map(({ value, label }) => ({
            id: value,
            label,
          })),
          onChange: (value) => {
            if (
              value === "default" ||
              value === "oldest" ||
              value === "space" ||
              value === "kind"
            )
              onOrderChange(value);
          },
        }}
        facts={facts}
        onFactChange={(id, shown) => {
          if (id === "unread")
            onFiltersChange({ ...filters, unread: shown ? ["yes"] : [] });
          else onDisplayChange?.({ ...display, [id]: shown });
        }}
        onMarkAllRead={all ? onMarkAllRead : undefined}
        changed={displayChanged}
        onReset={() => {
          if (view.onReset) {
            view.onReset();
          } else {
            onFiltersChange({});
            onOrderChange("default");
          }
          onDisplayChange?.(defaultInboxDisplay);
        }}
      />
    </div>
  );
}
