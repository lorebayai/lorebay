"use client";

import { Button } from "@lorebay/ui/button";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectLabel,
  SelectList,
  SelectTrigger,
  SelectValue,
} from "@lorebay/ui/select";
import { IconButton } from "@lorebay/ui/icon-button";
import { Textarea } from "@lorebay/ui/textarea";
import { Ellipsis } from "lucide-react";
import { useId, useLayoutEffect, useRef, useState } from "react";
import { ActionDialog } from "../../../../shell/dialog-parts";
import type { Request } from "../request";
import css from "./hand-off-view.module.css";

export type ManagementMode = "menu" | "hand-off" | "answer-later";

export type RequestTransfer = {
  eligible: readonly string[];
} & ({ intent: "hand-off" } | { intent: "reassign"; assignedTo: string });

function Choice({
  label,
  options,
  value,
  phone,
  fullWidth,
  onChange,
}: {
  label: string;
  options: readonly string[];
  value: string;
  phone: boolean;
  fullWidth?: boolean;
  onChange: (value: string) => void;
}) {
  return (
    <div className={css.field}>
      <Select
        value={value}
        presentation={phone ? "sheet" : "popover"}
        onValueChange={(next) => {
          if (typeof next === "string") onChange(next);
        }}
      >
        <SelectLabel>{label}</SelectLabel>
        <SelectTrigger
          className={css.select}
          size={fullWidth ? "lg" : undefined}
        >
          <SelectValue>{value}</SelectValue>
        </SelectTrigger>
        <SelectContent sheetTitle={label}>
          <SelectList>
            {options.map((option) => (
              <SelectItem key={option} value={option} label={option} />
            ))}
          </SelectList>
        </SelectContent>
      </Select>
    </div>
  );
}

export type RequestManagementProps = {
  phone: boolean;
  openInitially?: boolean;
  transfer?: RequestTransfer;
  days: readonly string[];
  initialDay?: string;
  request: Request;
  mode: ManagementMode;
  onMode: (mode: ManagementMode) => void;
  onTransfer: (person: string, reason: string) => void;
  onLater: (day: string) => void;
};

export function RequestManagementMenu({
  request,
  phone,
  transfer,
  days,
  openInitially,
  mode,
  onMode,
}: RequestManagementProps) {
  const [open, setOpen] = useState(openInitially ?? false);

  if (!transfer?.eligible.length && !days.length) return null;
  return (
    <span
      className={css.menu}
      data-phone={phone || undefined}
      data-inactive={mode !== "menu" || undefined}
    >
      <Menu
        open={mode === "menu" && open}
        onOpenChange={setOpen}
        presentation={phone ? "sheet" : "popover"}
      >
        <MenuTrigger
          render={
            <IconButton
              className={css.menuTrigger}
              data-request-menu={request.id}
              data-phone={phone || undefined}
              icon={Ellipsis}
              size="sm"
              label="More request actions"
            />
          }
        />
        <MenuContent align="end" aria-label="More request actions">
          {!!transfer?.eligible.length && (
            <MenuItem
              value="hand-off"
              onSelect={() => {
                setOpen(false);
                onMode("hand-off");
              }}
            >
              Hand off…
            </MenuItem>
          )}
          {days.length > 0 && (
            <MenuItem
              value="answer-later"
              onSelect={() => {
                setOpen(false);
                onMode("answer-later");
              }}
            >
              Answer later…
            </MenuItem>
          )}
        </MenuContent>
      </Menu>
    </span>
  );
}

export function RequestManagementForm({
  request,
  phone,
  transfer,
  days,
  initialDay,
  mode,
  onMode,
  onTransfer,
  onLater,
}: RequestManagementProps) {
  const [person, setPerson] = useState("");
  const [day, setDay] = useState(initialDay ?? days[0] ?? "");
  const [reason, setReason] = useState("");
  const id = useId();
  const form = useRef<HTMLFormElement>(null);
  const pane = useRef<HTMLElement | null>(null);
  const eligible = transfer?.eligible ?? [];
  const recipient = eligible.includes(person) ? person : (eligible[0] ?? "");
  const action =
    mode === "hand-off" && eligible.length > 0 ? transfer : undefined;
  const reassign = action?.intent === "reassign" ? action : undefined;
  const label = reassign ? "Reassign to" : "Hand to";

  useLayoutEffect(() => {
    if (mode !== "menu") {
      const pending = requestAnimationFrame(() =>
        form.current
          ?.querySelector<HTMLElement>('[role="combobox"]')
          ?.focus({ preventScroll: true }),
      );
      return () => {
        cancelAnimationFrame(pending);
      };
    }
  }, [mode]);

  function cancel() {
    setReason("");
    onMode("menu");
    if (!reassign) requestAnimationFrame(() => opener()?.focus());
  }

  function opener() {
    return (pane.current ?? document).querySelector<HTMLButtonElement>(
      `[data-request-menu="${CSS.escape(request.id)}"]`,
    );
  }

  if (mode === "menu") return null;

  const buttons = (
    <>
      <Button
        variant="primary"
        size={reassign ? "page-action" : undefined}
        type="submit"
        form={id}
        disabled={action ? !reason.trim() : !days.includes(day)}
      >
        {action ? `${label} ${recipient}` : `Answer by ${day}`}
      </Button>
      <Button
        type="button"
        variant="ghost"
        size={reassign ? "page-action" : undefined}
        onClick={cancel}
      >
        Cancel
      </Button>
    </>
  );
  const fields = (
    <form
      id={id}
      ref={(element) => {
        form.current = element;
        if (element)
          pane.current = element.closest(
            'section[aria-label="Selected record"]',
          );
      }}
      aria-label={reassign ? "Reassign" : action ? "Hand off" : "Answer later"}
      className={css.form}
      data-phone={phone || undefined}
      onSubmit={(event) => {
        event.preventDefault();
        if (!action && days.includes(day)) {
          onLater(day);
          cancel();
        } else if (action && recipient && reason.trim()) {
          onTransfer(recipient, reason.trim());
          onMode("menu");
        }
      }}
    >
      {action ? (
        <>
          <Choice
            label={label}
            options={eligible}
            value={recipient}
            phone={phone}
            fullWidth={Boolean(reassign)}
            onChange={setPerson}
          />
          <label className={css.field}>
            Why
            <Textarea
              required
              rows={2}
              value={reason}
              onChange={(event) => {
                setReason(event.target.value);
              }}
            />
          </label>
          <p className={css.consequence}>
            {reassign
              ? `It leaves ${reassign.assignedTo}'s list at once and goes to ${recipient}'s.`
              : "It leaves your list at once."}{" "}
            {request.asker} hears that it waits on {recipient} at its next call.
          </p>
        </>
      ) : (
        <>
          <Choice
            label="I’ll answer by"
            options={days}
            value={day}
            phone={phone}
            onChange={setDay}
          />
          <p className={css.consequence}>
            It stays in your list as “Seen · by {day}”, with one reminder then.{" "}
            {request.asker} hears it at its next call.
          </p>
        </>
      )}
      {!reassign && (
        <div className={css.formActions} data-phone={phone || undefined}>
          {buttons}
        </div>
      )}
    </form>
  );
  if (!reassign) return fields;
  return (
    <ActionDialog
      backLabel="Cancel"
      title={`Reassign ${request.asker}'s ${request.kind.toLowerCase()}?`}
      phone={phone}
      actions={buttons}
      onClose={cancel}
      finalFocus={opener}
    >
      {fields}
    </ActionDialog>
  );
}
