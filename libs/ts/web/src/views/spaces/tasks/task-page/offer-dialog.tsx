import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import {
  Combobox,
  ComboboxContent,
  ComboboxEmpty,
  ComboboxInput,
  ComboboxItem,
  ComboboxList,
  ComboboxTrigger,
} from "@lorebay/ui/combobox";
import { CopyButton } from "@lorebay/ui/copy-button";
import {
  Dialog,
  DialogBackdrop,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogTitle,
} from "@lorebay/ui/dialog";
import { Input } from "@lorebay/ui/input";
import { MenuItem } from "@lorebay/ui/menu";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { useRef, useState } from "react";
import type { OverlayLifecycle } from "../../../../shell/overlay-presence";
import css from "./decision-dialogs.module.css";
import picker from "./task-record.module.css";

export type OfferMode = "by_agent" | "by_hand";
type Person = { id: string; name: string; username: string };

export type OfferDraft = {
  mode: OfferMode;
  person?: Person;
  note: string;
};

export interface OfferControls {
  mode?: OfferMode;
  people?: readonly Person[];
  link?: string;
  draft?: OfferDraft;
  pending: boolean;
  error?: string;
  sentTo?: string;
  open: (mode: OfferMode) => void;
  close: () => void;
  update: (draft: OfferDraft) => void;
  retryPeople: () => void;
  send: (person: Person, note: string) => Promise<void>;
}

export function OfferMenuItem({ onSelect }: { onSelect: () => void }) {
  const t = useTranslations();
  return (
    <MenuItem onSelect={onSelect}>{t("web.taskOffer.dialog.menu")}</MenuItem>
  );
}

export function OfferAnnouncement({ name }: { name?: string }) {
  const t = useTranslations();
  return (
    <VisuallyHidden role="status">
      {name
        ? t("web.taskOffer.dialog.sent", { name: `\u2068${name}\u2069` })
        : ""}
    </VisuallyHidden>
  );
}

function PersonPicker({
  people,
  selected,
  onSelect,
  pending,
  phone,
}: {
  people: readonly Person[];
  selected?: Person;
  onSelect: (id: string | undefined) => void;
  pending: boolean;
  phone: boolean;
}) {
  const t = useTranslations();
  const [anchor, setAnchor] = useState<HTMLButtonElement | null>(null);
  const label = t("web.taskOffer.dialog.person");
  return (
    <Combobox
      presentation={phone ? "sheet" : "auto"}
      value={selected?.id ?? null}
      onValueChange={(value) => {
        onSelect(value ?? undefined);
      }}
    >
      <ComboboxTrigger
        ref={setAnchor}
        className={picker.goalTrigger}
        disabled={pending}
      >
        <span className={picker.goalValue} dir="auto">
          {selected?.name ?? t("web.taskOffer.dialog.choosePerson")}
        </span>
      </ComboboxTrigger>
      <ComboboxContent anchor={anchor} aria-label={label}>
        <ComboboxInput
          autoFocus
          aria-label={t("web.taskOffer.dialog.searchPeople")}
          placeholder={t("web.taskOffer.dialog.searchPeople")}
        />
        <ComboboxEmpty>{t("web.taskOffer.dialog.noMatch")}</ComboboxEmpty>
        <ComboboxList aria-label={label}>
          {people.map(({ id, name, username }) => (
            <ComboboxItem
              key={id}
              value={id}
              label={name}
              keywords={[username]}
            >
              <span className={picker.goalOption} dir="auto">
                {name} <bdi>@{username}</bdi>
              </span>
            </ComboboxItem>
          ))}
        </ComboboxList>
      </ComboboxContent>
    </Combobox>
  );
}

export function OfferDialog({
  lifecycle,
  draft,
  controls,
  task,
  phone,
  finalFocus,
}: {
  lifecycle: OverlayLifecycle;
  draft: OfferDraft;
  controls: OfferControls;
  task: { key: string; id: string; space: string; agent: string };
  phone: boolean;
  finalFocus: () => HTMLElement | null;
}) {
  const t = useTranslations();
  const prompt = useRef<HTMLParagraphElement>(null);
  const { people, pending, error, update, close } = controls;
  const { mode, person, note } = draft;
  const available = controls.mode === mode;
  const eligible = available
    ? people?.find(({ id }) => id === person?.id)
    : undefined;
  const refusal =
    available && person && people?.length && !eligible
      ? t("web.taskOffer.dialog.personUnavailable", {
          name: `\u2068${person.name}\u2069`,
        })
      : (error ??
        (!available ? t("web.taskOffer.dialog.unavailable") : undefined));
  const byAgent = mode === "by_agent";
  const canSubmit = lifecycle.open && eligible !== undefined && !pending;
  const text =
    byAgent && eligible
      ? t("web.taskOffer.dialog.givePrompt", {
          key: task.key,
          username: `@${eligible.username}`,
          person: eligible.id,
          reference:
            controls.link ??
            t("web.taskOffer.dialog.taskReference", {
              task: task.id,
              space: task.space,
            }),
        })
      : undefined;
  return (
    <Dialog
      {...lifecycle}
      presentation={phone ? "sheet" : "dialog"}
      dismissible={!pending}
      onOpenChange={(open, details) => {
        if (open) return;
        if (pending) details.cancel();
        else close();
      }}
    >
      <DialogBackdrop />
      <DialogContent
        inert={!lifecycle.open}
        finalFocus={finalFocus}
        initialFocus="content"
        className={css.dialog}
        data-phone={phone || undefined}
      >
        <form
          noValidate
          className={css.form}
          onSubmit={(event) => {
            event.preventDefault();
            if (canSubmit && !byAgent) void controls.send(eligible, note);
          }}
        >
          <div className={css.body}>
            <DialogTitle className={css.title}>
              {byAgent
                ? t.rich("web.taskOffer.dialog.agentTitle", {
                    agent: task.agent,
                    bdi: (chunks) => <bdi>{chunks}</bdi>,
                  })
                : t("web.taskOffer.dialog.title")}
            </DialogTitle>
            {available && people?.length ? (
              <PersonPicker
                people={people}
                selected={eligible}
                onSelect={(id) => {
                  update({
                    ...draft,
                    person: people.find((item) => item.id === id),
                  });
                }}
                pending={pending}
                phone={phone}
              />
            ) : person ? (
              <label className={css.field}>
                {t("web.taskOffer.dialog.person")}
                <Input dir="auto" value={person.name} readOnly />
              </label>
            ) : null}
            {available && !people?.length && (
              <p>
                {people
                  ? t("web.taskOffer.dialog.noPeople")
                  : t("web.taskOffer.dialog.peopleFailed")}
              </p>
            )}
            {!byAgent && (
              <label className={css.field}>
                {t("web.taskOffer.dialog.note")}
                <Input
                  dir="auto"
                  value={note}
                  onChange={(event) => {
                    update({ ...draft, note: event.target.value });
                  }}
                  disabled={pending}
                  readOnly={!available}
                />
              </label>
            )}
            {text && (
              <>
                <DialogDescription className={css.description}>
                  {t("web.taskOffer.taker.hint")}
                </DialogDescription>
                <p className={css.promptText} dir="auto" ref={prompt}>
                  {text}
                </p>
              </>
            )}
            {refusal && (
              <OutcomeLine outcome={{ kind: "refused", message: refusal }} />
            )}
          </div>
          <DialogFooter
            className={css.actions}
            // With Try again beside them, these are three actions, which keep their order.
            keepOrder={people === undefined && available}
          >
            <Button
              type="button"
              variant="secondary"
              onClick={close}
              disabled={pending}
            >
              {t("web.taskOffer.dialog.cancel")}
            </Button>
            {people === undefined && available && (
              <Button type="button" onClick={controls.retryPeople}>
                {t("web.taskOffer.taker.retry")}
              </Button>
            )}
            {byAgent ? (
              <CopyButton
                type="button"
                text={text ?? ""}
                label={t("web.taskOffer.dialog.copy")}
                selectionRef={prompt}
                disabled={!canSubmit}
                data-dialog-submit=""
              />
            ) : (
              <Button
                type="submit"
                variant="primary"
                disabled={!canSubmit}
                loading={pending}
                focusableWhenDisabled={pending}
              >
                {t("web.taskOffer.dialog.send")}
              </Button>
            )}
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
