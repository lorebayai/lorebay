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

export interface OfferControls {
  mode?: OfferMode;
  people?: readonly Person[];
  link?: string;
  pending: boolean;
  error?: string;
  sentTo?: string;
  reset: () => void;
  retryPeople: () => void;
  send: (person: Person, note: string) => Promise<boolean>;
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
      {name ? t("web.taskOffer.dialog.sent", { name }) : ""}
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
  mode,
  controls,
  task,
  phone,
  onClose,
  finalFocus,
}: {
  lifecycle: OverlayLifecycle;
  mode: OfferMode;
  controls: OfferControls;
  task: { key: string; id: string; space: string; agent: string };
  phone: boolean;
  onClose: () => void;
  finalFocus: () => HTMLElement | null;
}) {
  const t = useTranslations();
  const [personId, setPersonId] = useState<string>();
  const [note, setNote] = useState("");
  const prompt = useRef<HTMLParagraphElement>(null);
  const { people, pending, error } = controls;
  const selected = people?.find(({ id }) => id === personId);
  const byAgent = mode === "by_agent";
  const canSubmit =
    lifecycle.open &&
    controls.mode === mode &&
    selected !== undefined &&
    !pending;
  const text =
    byAgent && selected && controls.mode === mode
      ? t("web.taskOffer.dialog.givePrompt", {
          key: task.key,
          username: `@${selected.username}`,
          person: selected.id,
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
        else onClose();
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
          className={css.form}
          onSubmit={(event) => {
            event.preventDefault();
            if (canSubmit && !byAgent)
              void controls.send(selected, note).then((sent) => {
                if (sent) onClose();
              });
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
            {people?.length ? (
              <PersonPicker
                people={people}
                selected={selected}
                onSelect={setPersonId}
                pending={pending}
                phone={phone}
              />
            ) : (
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
                    setNote(event.target.value);
                  }}
                  disabled={pending}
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
            {error && (
              <OutcomeLine outcome={{ kind: "refused", message: error }} />
            )}
          </div>
          <div className={css.actions}>
            <Button
              type="button"
              variant="secondary"
              onClick={onClose}
              disabled={pending}
            >
              {t("web.taskOffer.dialog.cancel")}
            </Button>
            {people === undefined && controls.mode === mode && (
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
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}
