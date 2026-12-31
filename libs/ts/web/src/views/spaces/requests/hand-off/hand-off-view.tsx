"use client";

import { useTranslations } from "#translator";
import { useFormats, type Formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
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
import { ActionRow } from "../waiting-on-you/action-row";
import css from "./hand-off-view.module.css";

export type ManagementMode = "menu" | "hand-off" | "answer-later";

type PersonChoice = { id: string; name: string };
type ChoiceOption = string | PersonChoice;
type DisplayChoice = PersonChoice & {
  originalName?: string;
  description?: string;
  displayName: string;
};

const isoDayPattern = /^\d{4}-\d{2}-\d{2}$/;

function formatCalendarDay(format: Formats, day: string): string {
  if (!isoDayPattern.test(day)) return day;
  const parsed = Date.parse(`${day}T00:00:00Z`);
  if (!Number.isFinite(parsed)) return day;
  return format.dateTime(parsed, {
    weekday: "short",
    month: "short",
    day: "numeric",
    timeZone: "UTC",
  });
}

function recipientChoices(t: Translate, options: readonly ChoiceOption[]) {
  const people = options.map((option) =>
    typeof option === "string" ? { id: option, name: option } : option,
  );
  const names = new Set<string>();
  const duplicates = new Set<string>();
  for (const { name } of people) {
    if (names.has(name)) duplicates.add(name);
    names.add(name);
  }
  const label = ({ id, name }: PersonChoice) =>
    t("web.requestPages.handOff.recipientWithId", { name, id });
  const displayLabel = ({ id, name }: PersonChoice) =>
    t("web.requestPages.handOff.recipientWithId", {
      name: `\u2068${name}\u2069`,
      id: `\u2068${id}\u2069`,
    });
  const labelsClash = people.some(
    (person) => duplicates.has(person.name) && names.has(label(person)),
  );
  return options.map((option) =>
    typeof option !== "string" && (labelsClash || duplicates.has(option.name))
      ? {
          ...option,
          name: label(option),
          displayName: displayLabel(option),
          originalName: option.name,
          description: option.id,
        }
      : typeof option === "string"
        ? { id: option, name: option, displayName: option }
        : { ...option, displayName: option.name },
  );
}

function requestKindKey(kind: Request["kind"]) {
  switch (kind) {
    case "Question":
      return "question";
    case "Approval":
      return "approval";
    case "Review":
      return "review";
    default:
      return "goal";
  }
}

export type RequestTransfer = {
  eligible: readonly ChoiceOption[];
} & ({ intent: "hand-off" } | { intent: "reassign"; assignedTo: string });

function Choice({
  label,
  options,
  value,
  phone,
  fullWidth,
  empty,
  onChange,
}: {
  label: string;
  options: readonly DisplayChoice[];
  value: string;
  phone: boolean;
  fullWidth?: boolean;
  empty?: string;
  onChange: (value: string) => void;
}) {
  const selected = options.find(({ id }) => id === value);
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
          wrap={selected?.description !== undefined}
        >
          <SelectValue>{selected?.displayName ?? empty}</SelectValue>
        </SelectTrigger>
        <SelectContent sheetTitle={label}>
          <SelectList>
            {options.map(({ id, displayName, originalName, description }) => (
              <SelectItem
                key={id}
                value={id}
                label={displayName}
                description={description}
              >
                {originalName ?? displayName}
              </SelectItem>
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
  suspended?: boolean;
  onDismiss?: () => void;
  dismissLabel?: string;
};

export function RequestManagementMenu({
  request,
  phone,
  transfer,
  days,
  openInitially,
  mode,
  onMode,
  onDismiss,
  dismissLabel,
}: RequestManagementProps) {
  const t = useTranslations();
  const [open, setOpen] = useState(openInitially ?? false);

  if (!transfer?.eligible.length && !days.length && !onDismiss) return null;
  const moreActions = t("web.requestPages.handOff.moreActions");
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
              label={moreActions}
            />
          }
        />
        <MenuContent align="end" aria-label={moreActions}>
          {!!transfer?.eligible.length && (
            <MenuItem
              value="hand-off"
              onSelect={() => {
                setOpen(false);
                onMode("hand-off");
              }}
            >
              {t("web.requestPages.handOff.menuHandOff")}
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
              {t("web.requestPages.handOff.menuAnswerLater")}
            </MenuItem>
          )}
          {onDismiss && dismissLabel && (
            <MenuItem
              value="dismiss"
              onSelect={() => {
                setOpen(false);
                onDismiss();
              }}
            >
              {dismissLabel}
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
  suspended,
}: RequestManagementProps) {
  const t = useTranslations();
  const format = useFormats();
  const [person, setPerson] = useState<{
    id: string;
    bareId: boolean;
  } | null>();
  const [day, setDay] = useState(initialDay ?? days[0] ?? "");
  const [reason, setReason] = useState("");
  const id = useId();
  const form = useRef<HTMLFormElement>(null);
  const pane = useRef<HTMLElement | null>(null);
  const eligible = transfer?.eligible ?? [];
  const choices = recipientChoices(t, eligible);
  const explicit = choices.find(({ id }) => id === person?.id);
  const fallback =
    person === undefined || person?.bareId ? eligible[0] : undefined;
  if (!explicit && fallback && typeof fallback !== "string")
    setPerson({ id: fallback.id, bareId: false });
  const recipient =
    explicit ??
    (person === undefined || person?.bareId ? choices[0] : undefined);
  if (transfer && !suspended && person && !explicit && !person.bareId)
    setPerson(null);
  const action = mode === "hand-off" ? transfer : undefined;
  const reassign = action?.intent === "reassign" ? action : undefined;
  const actionKind = reassign ? "reassign" : "handOff";
  const label = t("web.requestPages.handOff.fieldLabel", {
    action: actionKind,
  });
  const dayOptions = days.map((value) => {
    const formatted = formatCalendarDay(format, value);
    return { id: value, name: formatted, displayName: formatted };
  });
  const dayLabel = formatCalendarDay(format, day);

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
        size="page-action"
        type="submit"
        form={id}
        disabled={
          suspended ||
          (action ? !recipient || !reason.trim() : !days.includes(day))
        }
      >
        {action
          ? recipient
            ? t("web.requestPages.handOff.submitTo", {
                action: actionKind,
                name: recipient.displayName,
              })
            : label
          : t("web.requestPages.handOff.answerBy", { day: dayLabel })}
      </Button>
      <Button type="button" variant="ghost" size="page-action" onClick={cancel}>
        {t("web.requestPages.handOff.cancel")}
      </Button>
    </>
  );
  const asker = request.askerLabel ?? request.asker;
  const fields = (
    <form
      noValidate
      id={id}
      ref={(element) => {
        form.current = element;
        if (element)
          pane.current = element.closest("section[data-request-pane]");
      }}
      aria-label={
        reassign
          ? t("web.requestPages.handOff.formReassign")
          : action
            ? t("web.requestPages.handOff.formHandOff")
            : t("web.requestPages.handOff.formAnswerLater")
      }
      className={css.form}
      data-phone={phone || undefined}
      onSubmit={(event) => {
        event.preventDefault();
        if (suspended) return;
        if (!action && days.includes(day)) {
          onLater(day);
          cancel();
        } else if (action && recipient && reason.trim()) {
          onTransfer(recipient.id, reason.trim());
          onMode("menu");
        }
      }}
    >
      {action ? (
        <>
          <Choice
            label={label}
            options={choices}
            value={recipient?.id ?? ""}
            phone={phone}
            fullWidth={Boolean(reassign)}
            empty={t("web.requestPages.handOff.choosePerson")}
            onChange={(id) => {
              setPerson({ id, bareId: eligible.includes(id) });
            }}
          />
          <label className={css.field}>
            {t("web.requestPages.handOff.why")}
            <Textarea
              aria-required
              rows={2}
              value={reason}
              onChange={(event) => {
                setReason(event.target.value);
              }}
            />
          </label>
          {recipient && (
            <p className={css.consequence}>
              {reassign
                ? t.rich("web.requestPages.handOff.reassignConsequence", {
                    assignedTo: reassign.assignedTo,
                    to: recipient.displayName,
                    asker,
                    bdi: (chunks) => <bdi>{chunks}</bdi>,
                  })
                : t.rich("web.requestPages.handOff.handOffConsequence", {
                    to: recipient.displayName,
                    asker,
                    bdi: (chunks) => <bdi>{chunks}</bdi>,
                  })}
            </p>
          )}
        </>
      ) : (
        <>
          <Choice
            label={t("web.requestPages.handOff.answerByLabel")}
            options={dayOptions}
            value={day}
            phone={phone}
            onChange={setDay}
          />
          <p className={css.consequence}>
            {t.rich("web.requestPages.handOff.laterConsequence", {
              day: dayLabel,
              asker,
              bdi: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </p>
        </>
      )}
      {!reassign && <ActionRow>{buttons}</ActionRow>}
    </form>
  );
  if (!reassign) return fields;
  return (
    <ActionDialog
      backLabel={t("web.requestPages.handOff.cancel")}
      title={t("web.requestPages.handOff.reassignTitle", {
        asker: `\u2068${asker}\u2069`,
        kind: requestKindKey(request.kind),
      })}
      phone={phone}
      actions={buttons}
      onClose={cancel}
      finalFocus={opener}
    >
      {fields}
    </ActionDialog>
  );
}
