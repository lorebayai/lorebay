"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { Input } from "@lorebay/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectList,
  SelectTrigger,
  SelectValue,
} from "@lorebay/ui/select";
import { Textarea } from "@lorebay/ui/textarea";
import { useEffect, useId, useRef } from "react";
import { ActionRow } from "../../requests/waiting-on-you/action-row";
import type { ReviewChange, ReviewContext, ReviewEdits } from "./review-model";
import css from "./focused-review.module.css";

export interface EditDraft {
  words: string;
  path?: string;
}

export function editDraft(change: ReviewChange, edits?: ReviewEdits) {
  const path = edits?.destinationPath ?? change.destinationPath;
  return {
    words: edits?.name ?? edits?.after ?? change.after,
    path: path && `/${path.join("/")}`,
  } satisfies EditDraft;
}

export function ReviewEdit({
  change,
  value: { words, path },
  folders,
  phone,
  rule,
  focusOnOpen,
  onValueChange,
  onSubmit,
  onCancel,
  disabled,
}: {
  change: ReviewChange;
  value: EditDraft;
  folders: ReviewContext["folders"];
  phone: boolean;
  rule: boolean;
  focusOnOpen: boolean;
  onValueChange: (value: EditDraft) => void;
  onSubmit: (edits: ReviewEdits) => void;
  onCancel: () => void;
  disabled?: boolean;
}) {
  const t = useTranslations();
  const labelId = useId();
  const form = useRef<HTMLFormElement>(null);
  const move = change.kind === "move";
  const rename = change.kind === "rename";
  const destination = folders.find(
    (folder) => `/${folder.path.join("/")}` === path,
  );
  const ready =
    !disabled && (move ? Boolean(destination) : Boolean(words.trim()));

  useEffect(() => {
    if (!focusOnOpen) return;
    form.current
      ?.querySelector<HTMLElement>(
        "input:not([type=hidden]), textarea, [role=combobox]",
      )
      ?.focus({ preventScroll: true });
    form.current?.scrollIntoView({ block: "nearest" });
  }, [focusOnOpen]);

  return (
    <form
      noValidate
      ref={form}
      className={css.form}
      onSubmit={(event) => {
        event.preventDefault();
        if (!ready) return;
        if (move && destination)
          onSubmit({ destinationPath: destination.path });
        else if (rename) onSubmit({ name: words.trim() });
        else onSubmit({ after: words.trim() });
      }}
      onKeyDown={(event) => {
        if (
          event.defaultPrevented ||
          event.key !== "Escape" ||
          event.nativeEvent.isComposing
        )
          return;
        event.preventDefault();
        event.stopPropagation();
        onCancel();
      }}
    >
      <label htmlFor={labelId}>
        {move
          ? t("web.knowledgeReview.reviewEdit.destination")
          : rename
            ? t("web.knowledgeReview.reviewEdit.name")
            : t("web.knowledgeReview.reviewEdit.proposedWording")}
      </label>
      {move ? (
        <Select
          value={path ?? null}
          onValueChange={(next) => {
            onValueChange({ words, path: next ?? undefined });
          }}
        >
          <SelectTrigger id={labelId}>
            <SelectValue>{destination?.label}</SelectValue>
          </SelectTrigger>
          <SelectContent
            sheetTitle={t("web.knowledgeReview.reviewEdit.destination")}
          >
            <SelectList>
              {folders.map((folder) => {
                const value = `/${folder.path.join("/")}`;
                return (
                  <SelectItem key={value} value={value}>
                    {folder.label}
                  </SelectItem>
                );
              })}
            </SelectList>
          </SelectContent>
        </Select>
      ) : rename ? (
        <Input
          dir="auto"
          id={labelId}
          aria-required
          value={words}
          onChange={(event) => {
            onValueChange({ words: event.target.value, path });
          }}
        />
      ) : (
        <Textarea
          id={labelId}
          rows={3}
          aria-required
          value={words}
          onChange={(event) => {
            onValueChange({ words: event.target.value, path });
          }}
        />
      )}
      <ActionRow>
        <Button
          type="button"
          size={phone ? "touch" : "lg"}
          variant="secondary"
          onClick={onCancel}
        >
          {t("web.knowledgeReview.reviewEdit.cancel")}
        </Button>
        <Button
          type="submit"
          size={phone ? "touch" : "lg"}
          variant="primary"
          disabled={!ready}
        >
          {rule
            ? t("web.knowledgeReview.reviewEdit.submitRule")
            : t("web.knowledgeReview.reviewEdit.submit")}
        </Button>
      </ActionRow>
    </form>
  );
}
