"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import {
  isTextRead,
  markTextRead,
  markTextUnread,
  ReadFirstButton,
  readFirstKey,
  TextEnd,
  useTextRead,
} from "@lorebay/ui/read-first";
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
}) {
  const t = useTranslations();
  const labelId = useId();
  const form = useRef<HTMLFormElement>(null);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const move = change.kind === "move";
  const rename = change.kind === "rename";
  const destination = folders.find(
    (folder) => `/${folder.path.join("/")}` === path,
  );
  const ready = move ? Boolean(destination) : Boolean(words.trim());
  const editKey = readFirstKey(
    "review-edit",
    change.id,
    change.kind,
    move ? (path ?? "") : words.trim(),
  );
  const editRead = useTextRead(editKey);
  const syncTextareaRead = () => {
    const el = textareaRef.current;
    if (!el) return;
    if (
      el.scrollHeight <= el.clientHeight + 1 ||
      el.scrollTop + el.clientHeight >= el.scrollHeight - 2
    ) {
      markTextRead(editKey);
    } else {
      markTextUnread(editKey);
    }
  };

  useEffect(() => {
    if (!move && !rename) syncTextareaRead();
  });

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
      ref={form}
      className={css.form}
      onSubmit={(event) => {
        event.preventDefault();
        if (!ready || !isTextRead(editKey)) return;
        if (move && destination)
          onSubmit({ destinationPath: destination.path });
        else if (rename) onSubmit({ name: words.trim() });
        else onSubmit({ after: words.trim() });
      }}
      onKeyDown={(event) => {
        if (event.defaultPrevented || event.key !== "Escape") return;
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
          id={labelId}
          required
          value={words}
          onChange={(event) => {
            onValueChange({ words: event.target.value, path });
          }}
        />
      ) : (
        <Textarea
          ref={textareaRef}
          id={labelId}
          rows={3}
          required
          value={words}
          onScroll={syncTextareaRead}
          onChange={(event) => {
            onValueChange({ words: event.target.value, path });
          }}
        />
      )}
      {(move || rename) && <TextEnd textKey={editKey} />}
      <div className={css.actions}>
        <ReadFirstButton
          textKey={editKey}
          onShowRest={
            !move && !rename
              ? () => {
                  const el = textareaRef.current;
                  if (!el) return;
                  el.scrollBy({
                    top: Math.max(48, Math.round(el.clientHeight * 0.7)),
                    behavior: "auto",
                  });
                  syncTextareaRead();
                }
              : undefined
          }
          type="submit"
          size={phone ? "touch" : "lg"}
          variant="primary"
          disabled={!ready && editRead !== false}
        >
          {rule
            ? t("web.knowledgeReview.reviewEdit.submitRule")
            : t("web.knowledgeReview.reviewEdit.submit")}
        </ReadFirstButton>
        <Button
          type="button"
          size={phone ? "touch" : "lg"}
          variant="ghost"
          onClick={onCancel}
        >
          {t("web.knowledgeReview.reviewEdit.cancel")}
        </Button>
      </div>
    </form>
  );
}
