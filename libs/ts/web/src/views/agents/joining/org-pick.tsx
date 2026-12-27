"use client";

import {
  Select,
  SelectContent,
  SelectItem,
  SelectLabel,
  SelectList,
  SelectTrigger,
  SelectValue,
} from "@lorebay/ui/select";
import { Tile, type TileProps } from "@lorebay/ui/tile";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import styles from "./org-pick.module.css";

export type OrgOption = {
  id: string;
  name: string;
  letter: string;
  tone: NonNullable<TileProps["tone"]>;
  address?: string;
  description?: string;
  disabled?: boolean;
};

export function OrgPick({
  label,
  placeholder,
  hidden = false,
  value,
  onChange,
  options,
  disabled = false,
}: {
  label: string;
  placeholder: string;
  hidden?: boolean;
  value: string;
  onChange: (value: string) => void;
  options: readonly OrgOption[];
  disabled?: boolean;
}) {
  const picked = options.find((option) => option.id === value);

  return (
    <div className={styles.picker}>
      <Select
        value={value || null}
        placeholder={placeholder}
        onValueChange={(next) => {
          if (next !== null) onChange(next);
        }}
        disabled={disabled}
      >
        <SelectLabel>
          {hidden ? <VisuallyHidden>{label}</VisuallyHidden> : label}
        </SelectLabel>
        <SelectTrigger size="lg">
          {picked && (
            <Tile letter={picked.letter} tone={picked.tone} size="sm" />
          )}
          <SelectValue>{picked && <bdi>{picked.name}</bdi>}</SelectValue>
        </SelectTrigger>
        <SelectContent size="lg" sheetTitle={label}>
          <SelectList>
            {options.map((option) => (
              <SelectItem
                key={option.id}
                value={option.id}
                label={option.name}
                disabled={option.disabled}
                description={
                  option.address
                    ? `\u2066${option.address}\u2069`
                    : option.description
                }
              >
                <span className={styles.option}>
                  <Tile letter={option.letter} tone={option.tone} size="sm" />
                  <span>
                    <bdi>{option.name}</bdi>
                  </span>
                </span>
              </SelectItem>
            ))}
          </SelectList>
        </SelectContent>
      </Select>
    </div>
  );
}
