"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import {
  Menu,
  MenuContent,
  MenuGroup,
  MenuGroupLabel,
  MenuItemIndicator,
  MenuRadioGroup,
  MenuRadioItem,
  MenuSeparator,
  MenuTrigger,
} from "@lorebay/ui/menu";
import { ChevronsUpDown } from "lucide-react";
import type { GroupBy } from "./kanban-board";

const groupValues: GroupBy[] = ["status", "agent", "goal"];

export function BoardSort({
  sort,
  sortOptions,
  onSort,
  groupBy,
  onGroupBy,
  phone,
}: {
  sort: string;
  sortOptions: readonly { value: string; label: string }[];
  onSort: (value: string) => void;
  groupBy: GroupBy;
  onGroupBy: (value: GroupBy) => void;
  phone: boolean;
}) {
  const t = useTranslations();
  const selected =
    sortOptions.find((option) => option.value === sort)?.label ??
    t("web.taskBoard.board.sort.label");
  const label =
    groupBy === "status"
      ? selected
      : t("web.taskBoard.board.sort.byGroup", { group: groupBy });
  return (
    <Menu presentation={phone ? "sheet" : "popover"}>
      <MenuTrigger
        aria-label={t("web.taskBoard.board.sort.sortAria", { label })}
        render={
          <Button leadingIcon={ChevronsUpDown} size={phone ? "touch" : "sm"} />
        }
      >
        {label}
      </MenuTrigger>
      <MenuContent
        align="end"
        variant="view"
        aria-label={t("web.taskBoard.board.sort.label")}
      >
        <MenuGroup>
          <MenuGroupLabel>{t("web.taskBoard.board.sort.label")}</MenuGroupLabel>
          <MenuRadioGroup value={sort} onValueChange={onSort}>
            {sortOptions.map((option) => (
              <MenuRadioItem
                value={option.value}
                key={option.value}
                closeOnSelect
              >
                {option.label}
                <MenuItemIndicator />
              </MenuRadioItem>
            ))}
          </MenuRadioGroup>
        </MenuGroup>
        <MenuSeparator />
        <MenuGroup>
          <MenuGroupLabel>
            {t("web.taskBoard.board.sort.groupBy")}
          </MenuGroupLabel>
          <MenuRadioGroup
            value={groupBy}
            onValueChange={(value) => {
              if (value === "status" || value === "agent" || value === "goal")
                onGroupBy(value);
            }}
          >
            {groupValues.map((value) => (
              <MenuRadioItem value={value} key={value} closeOnSelect>
                {t("web.taskBoard.board.sort.groupOption", { group: value })}
                <MenuItemIndicator />
              </MenuRadioItem>
            ))}
          </MenuRadioGroup>
        </MenuGroup>
      </MenuContent>
    </Menu>
  );
}
