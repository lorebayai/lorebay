"use client";

import { Button } from "@lorebay/ui/button";
import { Checkbox, CheckboxIndicator } from "@lorebay/ui/checkbox";
import type { FilterSelections } from "@lorebay/ui/filter-bar";
import {
  PhoneSheet,
  PhoneSheetAction,
  PhoneSheetContent,
  PhoneSheetTrigger,
} from "@lorebay/ui/phone-sheet";
import { ListFilter } from "lucide-react";
import { useState } from "react";
import styles from "./my-agents-view.module.css";

export type AgentRosterFilter = {
  id: "status" | "space" | "tool" | "connection";
  label: string;
  options: readonly { value: string; label: string; count?: number }[];
};

export function RosterFilters({
  fields,
  value,
  onChange,
  phone,
}: {
  fields: readonly AgentRosterFilter[];
  value: FilterSelections;
  onChange: (value: FilterSelections) => void;
  phone: boolean;
}) {
  const [draft, setDraft] = useState(value);
  const active = Object.values(value).reduce(
    (sum, values) => sum + values.length,
    0,
  );
  return (
    <PhoneSheet
      onOpenChange={(open) => {
        if (open) setDraft(value);
      }}
    >
      <PhoneSheetTrigger
        className={phone ? styles.phoneFilters : undefined}
        render={<Button size="md" leadingIcon={ListFilter} />}
      >
        {active ? `Filters · ${String(active)}` : "Filters"}
      </PhoneSheetTrigger>
      <PhoneSheetContent
        variant="question"
        title="Filters"
        initialFocus="content"
        detail={fields.map(({ id, label, options }) => (
          <fieldset className={styles.filterGroup} key={id}>
            <legend>{label}</legend>
            {options.map(({ value, label, count }) => {
              const selected = draft[id] ?? [];
              return (
                <label key={value} className={styles.filterOption}>
                  <Checkbox
                    aria-label={label}
                    checked={selected.includes(value)}
                    onCheckedChange={(checked) => {
                      setDraft((current) => {
                        const values = current[id] ?? [];
                        return {
                          ...current,
                          [id]:
                            checked === true
                              ? [...values, value]
                              : values.filter((choice) => choice !== value),
                        };
                      });
                    }}
                  >
                    <CheckboxIndicator />
                  </Checkbox>
                  <span>{label}</span>
                  {count !== undefined && <span>{count}</span>}
                </label>
              );
            })}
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
}
