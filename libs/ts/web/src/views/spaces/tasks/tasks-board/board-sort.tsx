"use client";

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

const groupOptions: { value: GroupBy; label: string }[] = [
  { value: "status", label: "Status" },
  { value: "agent", label: "Agent" },
  { value: "goal", label: "Goal" },
];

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
  const selected =
    sortOptions.find((option) => option.value === sort)?.label ?? "Sort";
  const view = groupOptions.find((option) => option.value === groupBy)?.label;
  const label =
    groupBy === "status" ? selected : `By ${view?.toLowerCase() ?? groupBy}`;
  return (
    <Menu presentation={phone ? "sheet" : "popover"}>
      <MenuTrigger
        aria-label={"Sort: " + label}
        render={
          <Button leadingIcon={ChevronsUpDown} size={phone ? "touch" : "sm"} />
        }
      >
        {label}
      </MenuTrigger>
      <MenuContent align="end" variant="view" aria-label="Sort">
        <MenuGroup>
          <MenuGroupLabel>Sort</MenuGroupLabel>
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
          <MenuGroupLabel>Group by</MenuGroupLabel>
          <MenuRadioGroup
            value={groupBy}
            onValueChange={(value) => {
              if (value === "status" || value === "agent" || value === "goal")
                onGroupBy(value);
            }}
          >
            {groupOptions.map((option) => (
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
      </MenuContent>
    </Menu>
  );
}
