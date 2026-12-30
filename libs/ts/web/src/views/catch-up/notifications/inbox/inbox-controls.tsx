"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { DisplayMenu } from "@lorebay/ui/display-menu";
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
      value: filters[field.id]?.[0],
      options: field.options,
      onChange: (value: string | undefined) => {
        onFiltersChange({
          ...filters,
          [field.id]: value ? [value] : [],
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
  const shows = onDisplayChange
    ? [
        {
          id: "space",
          label: t("web.catchUp.inbox.showSpace"),
          checked: display.space,
          onChange: (checked: boolean) => {
            onDisplayChange({ ...display, space: checked });
          },
        },
        {
          id: "kind",
          label: t("web.catchUp.inbox.showKind"),
          checked: display.kind,
          onChange: (checked: boolean) => {
            onDisplayChange({ ...display, kind: checked });
          },
        },
        {
          id: "age",
          label: t("web.catchUp.inbox.showAge"),
          checked: display.age,
          onChange: (checked: boolean) => {
            onDisplayChange({ ...display, age: checked });
          },
        },
      ]
    : [];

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
        sort={{
          value: order,
          options: sortOptions,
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
        shows={shows}
        unreadOnly={
          all
            ? {
                checked: Boolean(filters.unread?.length),
                onChange: (checked) => {
                  onFiltersChange({
                    ...filters,
                    unread: checked ? ["yes"] : [],
                  });
                },
              }
            : undefined
        }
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
