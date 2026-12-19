"use client";

import { Button } from "@lorebay/ui/button";
import { Textarea } from "@lorebay/ui/textarea";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { Input } from "@lorebay/ui/input";
import { MarkdownEditor } from "@lorebay/ui/markdown-editor";
import { DatePicker } from "@lorebay/ui/date-picker";
import { DiffView } from "@lorebay/ui/diff-view";
import { Field, FieldLabel } from "@lorebay/ui/field";
import {
  Meter,
  MeterIndicator,
  MeterLabel,
  MeterTrack,
} from "@lorebay/ui/meter";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectLabel,
  SelectList,
  SelectTrigger,
  SelectValue,
} from "@lorebay/ui/select";
import { Face } from "@lorebay/ui/space-list";
import { useId, useRef, useState } from "react";
import {
  cleanPaste,
  customFolderPathSegments,
  hasDraftChanges,
  sameEntryPath,
  sameFolderPaths,
  slugifyKnowledgeSegment,
  ruleImpact,
  ruleNote,
  type Draft,
} from "./entry-draft";
import type { Entry, KnowledgeFolderOption } from "../library/model";
import css from "./entry-editor.module.css";

const optionKey = (path: readonly string[]) => `path:${path.join("/")}`;

function normalizeTitle(value: string) {
  return value.replace(/[\r\n]+/g, " ");
}

export function EntryEditor({
  draft,
  spaceName,
  update,
  initial,
  entries,
  folderOf,
  phone,
  canAttach,
  removedSecrets = 0,
  conflict: changed,
  onResolveConflict,
  availableFolders,
  today,
  entryHref,
  impact,
  onConfirm,
  formId,
  creating,
  canSetReviewDate,
  canMarkRule = true,
}: {
  draft: Draft;
  spaceName: string;
  update: (value: Draft) => void;
  initial: Draft;
  entries: readonly Entry[];
  folderOf: (id: string) => string;
  phone: boolean;
  canAttach: boolean;
  removedSecrets?: number;
  conflict?: { body: string; who: string; date: string };
  onResolveConflict?: () => void;
  availableFolders: readonly (string | KnowledgeFolderOption)[];
  today: string;
  entryHref: (id: string) => string | undefined;
  impact: ReturnType<typeof ruleImpact>;
  onConfirm: (draft: Draft) => void;
  formId: string;
  creating: boolean;
  canSetReviewDate: boolean;
  canMarkRule?: boolean;
}) {
  const [secrets, setSecrets] = useState(removedSecrets);
  const [acknowledged, setAcknowledged] = useState<typeof changed>();
  if (!changed && acknowledged) setAcknowledged(undefined);
  const conflict =
    changed &&
    (changed.body !== acknowledged?.body ||
      changed.who !== acknowledged.who ||
      changed.date !== acknowledged.date)
      ? changed
      : undefined;
  const [error, setError] = useState("");
  const [customFolders, setCustomFolders] = useState<string[]>([]);
  const [newFolder, setNewFolder] = useState("");
  const [namingFolder, setNamingFolder] = useState(false);
  const baseOptions = availableFolders.map((item) =>
    typeof item === "string"
      ? { key: item, label: item, path: undefined }
      : { key: optionKey(item.path), label: item.label, path: item.path },
  );
  const folderOptions = [
    ...baseOptions,
    ...customFolders
      .filter(
        (name) =>
          !baseOptions.some((option) => option.label === name && !option.path),
      )
      .map((name) => ({ key: `custom:${name}`, label: name, path: undefined })),
  ];
  const labelCounts = new Map<string, number>();
  for (const option of folderOptions) {
    labelCounts.set(option.label, (labelCounts.get(option.label) ?? 0) + 1);
  }
  const selectedFolderKey = namingFolder
    ? "new"
    : draft.folderPath !== undefined
      ? optionKey(draft.folderPath)
      : (folderOptions.find((option) => option.label === draft.folder)?.key ??
        draft.folder);
  const attachmentInput = useRef<HTMLInputElement>(null);
  const similarId = useId();
  const placementId = useId();
  const size = phone ? "touch" : "lg";
  const showLimit = canMarkRule && (draft.rule || initial.rule);
  const latest = changed?.body ?? initial.body;
  const path = draft.folder + " › " + draft.name;
  const folderEntries = creating
    ? entries
        .filter(({ id, proposed, canonicalPath }) => {
          if (proposed) return false;
          if (draft.folderPath !== undefined && canonicalPath !== undefined) {
            return sameFolderPaths(canonicalPath, draft.folderPath);
          }
          return folderOf(id) === draft.folder;
        })
        .map(({ name }) => name)
        .sort((a, b) => a.localeCompare(b))
    : [];
  const before = folderEntries.findLast(
    (name) => name.localeCompare(draft.name) <= 0,
  );
  const after = folderEntries.find(
    (name) => name.localeCompare(draft.name) > 0,
  );
  const placement =
    before && after
      ? `Between ${before} and ${after}`
      : before
        ? `After ${before}`
        : after
          ? `Before ${after}`
          : "First entry in this folder";
  const words = `${draft.name} ${draft.summary}`
    .toLowerCase()
    .split(/[^\p{L}\p{N}]+/u)
    .filter((word) => word.length >= 4);
  const similar = creating
    ? entries
        .filter(({ proposed }) => !proposed)
        .map((entry) => ({
          entry,
          matches: words.filter((word) =>
            `${entry.name} ${entry.summary}`.toLowerCase().includes(word),
          ).length,
        }))
        .filter(({ matches }) => matches > 0)
        .sort((a, b) => b.matches - a.matches)
        .slice(0, 3)
        .map(({ entry }) => entry)
    : [];
  const linked = entries.flatMap(({ id, name, removed, proposed }) => {
    const href = entryHref(id);
    return href && !removed && !proposed
      ? [{ slug: id, name, path: folderOf(id), href }]
      : [];
  });

  return (
    <form
      id={formId}
      className={css.editor}
      onPasteCapture={(event) => {
        const target = event.target;
        if (
          !(target instanceof HTMLTextAreaElement) ||
          target.disabled ||
          target.readOnly
        )
          return;
        const field = target.hasAttribute("data-draft-title")
          ? "name"
          : target.hasAttribute("data-draft-summary")
            ? "summary"
            : css.editorBody && target.closest(`.${css.editorBody}`)
              ? "body"
              : undefined;
        if (!field) return;
        const cleaned = cleanPaste(event.clipboardData.getData("text/plain"));
        if (!cleaned.removed) return;
        event.preventDefault();
        setSecrets((count) => count + cleaned.removed);
        const text =
          field === "name"
            ? normalizeTitle(cleaned.value)
            : cleaned.value.replace(/\r\n?/g, "\n");
        const { selectionStart, selectionEnd, maxLength, value } = target;
        const available =
          maxLength - (value.length - (selectionEnd - selectionStart));
        const clipped =
          maxLength < 0 ? text : text.slice(0, Math.max(0, available));
        const insertion = clipped.isWellFormed()
          ? clipped
          : clipped.slice(0, -1).toWellFormed();
        target.setRangeText(insertion, selectionStart, selectionEnd, "end");
        update({ ...draft, [field]: target.value });
      }}
      onKeyDown={(event) => {
        if (
          event.key !== "Enter" ||
          event.shiftKey ||
          event.nativeEvent.isComposing ||
          event.defaultPrevented
        )
          return;
        if (
          !(event.target instanceof HTMLTextAreaElement) ||
          !event.target.matches("[data-draft-title], [data-draft-summary]")
        )
          return;
        event.preventDefault();
        event.currentTarget.requestSubmit();
      }}
      onSubmit={(event) => {
        event.preventDefault();
        if (!hasDraftChanges(draft, initial)) return;
        if (!draft.name.trim() || !draft.summary.trim() || !draft.body.trim()) {
          setError("Add a title, a summary, and body text.");
          return;
        }
        if (namingFolder) {
          setError(
            newFolder.trim()
              ? "Choose Use folder to place this entry in the new folder."
              : "Enter a name for the new folder.",
          );
          return;
        }
        if (!draft.folder.trim()) {
          setError("Choose a folder for this entry.");
          return;
        }
        const intendedSlug = slugifyKnowledgeSegment(draft.name);
        if (
          (creating || !sameEntryPath(draft, initial)) &&
          entries.some(({ id, name, slug, canonicalPath }) => {
            if (
              sameEntryPath(
                { folder: folderOf(id), folderPath: canonicalPath, name },
                draft,
              )
            ) {
              return true;
            }
            return Boolean(
              creating &&
              draft.folderPath !== undefined &&
              canonicalPath !== undefined &&
              sameFolderPaths(canonicalPath, draft.folderPath, true) &&
              intendedSlug &&
              slug?.toLowerCase() === intendedSlug,
            );
          })
        ) {
          setError(
            "This entry’s path is taken. Choose a new name in its folder.",
          );
          return;
        }
        if (impact.restriction) return;
        if (conflict) {
          setError(
            "Read what changed and choose how to continue before publishing.",
          );
          return;
        }
        setError("");
        const name = cleanPaste(draft.name);
        const summary = cleanPaste(draft.summary);
        if (name.removed + summary.removed) {
          setSecrets((count) => count + name.removed + summary.removed);
          update({ ...draft, name: name.value, summary: summary.value });
          return;
        }
        onConfirm(draft);
      }}
    >
      <div className={css.editorIdentity}>
        <div className={css.editorOptions}>
          <div className={css.editorChoice}>
            <Select
              presentation={phone ? "sheet" : "popover"}
              value={selectedFolderKey || null}
              onValueChange={(value) => {
                if (value === "new") setNamingFolder(true);
                else if (typeof value === "string") {
                  const picked = folderOptions.find(
                    (option) => option.key === value,
                  );
                  setNamingFolder(false);
                  if (picked) {
                    update({
                      ...draft,
                      folder: picked.label,
                      folderPath: picked.path,
                    });
                  }
                }
              }}
            >
              <SelectLabel>Folder</SelectLabel>
              <SelectTrigger
                size="lg"
                className={css.editorChoiceTrigger}
                aria-describedby={
                  creating &&
                  draft.name.trim() &&
                  draft.folder.trim() &&
                  !namingFolder
                    ? placementId
                    : undefined
                }
              >
                <SelectValue placeholder="Choose a folder">
                  {namingFolder
                    ? "New folder…"
                    : draft.folder.trim()
                      ? draft.folder
                      : undefined}
                </SelectValue>
              </SelectTrigger>
              <SelectContent className={css.sheetInset}>
                <SelectList>
                  {folderOptions.map((option) => (
                    <SelectItem key={option.key} value={option.key}>
                      {(labelCounts.get(option.label) ?? 0) > 1 &&
                      option.path?.length
                        ? `${option.label} (${option.path.join("/")})`
                        : option.label}
                    </SelectItem>
                  ))}
                  <SelectItem value="new">New folder…</SelectItem>
                </SelectList>
              </SelectContent>
            </Select>
            {creating &&
              draft.name.trim() &&
              draft.folder.trim() &&
              !namingFolder && (
                <p className={css.placement} id={placementId}>
                  {placement}
                </p>
              )}
          </div>
          {canMarkRule && (
            <div className={css.editorChoice}>
              <Select
                presentation={phone ? "sheet" : "popover"}
                value={draft.rule ? "rule" : "reference"}
                onValueChange={(value) => {
                  if (typeof value === "string")
                    update({ ...draft, rule: value === "rule" });
                }}
              >
                <SelectLabel>Kind</SelectLabel>
                <SelectTrigger size="lg" className={css.editorChoiceTrigger}>
                  <SelectValue>{draft.rule ? "Rule" : "Reference"}</SelectValue>
                </SelectTrigger>
                <SelectContent className={css.sheetInset}>
                  <SelectList>
                    <SelectItem value="reference">Reference</SelectItem>
                    <SelectItem value="rule">Rule</SelectItem>
                  </SelectList>
                </SelectContent>
              </Select>
            </div>
          )}
        </div>
        {namingFolder && (
          <div className={css.formGrid}>
            <label className={css.editField}>
              New folder name
              <Input
                value={newFolder}
                onChange={(event) => {
                  setNewFolder(event.target.value);
                }}
              />
            </label>
            <Button
              variant="secondary"
              size={size}
              disabled={!newFolder.trim()}
              onClick={() => {
                const name = newFolder.trim();
                const customPath = customFolderPathSegments(name);
                setCustomFolders((prev) =>
                  prev.includes(name) ? prev : [...prev, name],
                );
                update({ ...draft, folder: name, folderPath: customPath });
                setNamingFolder(false);
              }}
            >
              Use folder
            </Button>
          </div>
        )}
        <label className={css.titleField}>
          <VisuallyHidden>Title</VisuallyHidden>
          <Textarea
            variant="document-title"
            data-draft-title=""
            rows={1}
            maxRows={6}
            required
            value={draft.name}
            placeholder="Entry title"
            onChange={(event) => {
              update({
                ...draft,
                name: normalizeTitle(event.target.value),
              });
            }}
          />
        </label>
        {phone ? (
          <Field className={css.summaryPhone}>
            <FieldLabel>Summary</FieldLabel>
            <Textarea
              data-draft-summary=""
              rows={2}
              maxRows={5}
              required
              maxLength={120}
              value={draft.summary}
              onChange={(event) => {
                update({ ...draft, summary: event.target.value });
              }}
            />
          </Field>
        ) : (
          <label className={css.summaryField}>
            <VisuallyHidden>Summary</VisuallyHidden>
            <Textarea
              variant="document-summary"
              data-draft-summary=""
              rows={1}
              maxRows={5}
              required
              maxLength={120}
              value={draft.summary}
              placeholder="Summary"
              onChange={(event) => {
                update({ ...draft, summary: event.target.value });
              }}
            />
          </label>
        )}
        {draft.summary.length >= 100 && (
          <small>{draft.summary.length} of 120</small>
        )}
        {similar.length > 0 && (
          <section className={css.similar} aria-labelledby={similarId}>
            <h2 id={similarId}>Similar</h2>
            <ul>
              {similar.map(({ id, name, summary }) => (
                <li key={id}>
                  <strong>{name}</strong>
                  <small>{summary}</small>
                </li>
              ))}
            </ul>
          </section>
        )}
        {showLimit &&
          (impact.next >= 80 ? (
            <div className={css.rulesMeter}>
              <Meter
                value={Math.min(impact.next, 100)}
                tone={impact.restriction ? "danger" : "default"}
              >
                <MeterLabel className={css.rulesMeterLabel}>
                  {impact.text}
                </MeterLabel>
                <MeterTrack>
                  <MeterIndicator />
                </MeterTrack>
              </Meter>
              {!impact.restriction && <p>{ruleNote(spaceName)}</p>}
            </div>
          ) : (
            <p className={css.ruleCaption}>
              {impact.text}
              {draft.rule && ` · ${ruleNote(spaceName)}`}
            </p>
          ))}
      </div>
      {conflict && (
        <section
          className={css.conflict}
          aria-label="Entry changed since you opened it"
        >
          <h2>Entry changed since you opened it</h2>
          <DiffView
            path={draft.folder}
            title={draft.name}
            header="legend"
            surface="embedded"
            className={css.conflictDiff}
            changes={[
              {
                byline: (
                  <span className={css.identity}>
                    <Face name={conflict.who} />
                    <span>
                      {conflict.who}
                      <span className={css.unbroken}> · {conflict.date}</span>
                    </span>
                  </span>
                ),
                body: { before: initial.body, after: latest },
              },
            ]}
          />
          <div className={css.decisionActions} data-phone={phone || undefined}>
            <Button
              size={phone ? "page-action" : size}
              variant="primary"
              onClick={() => {
                update({ ...draft, body: latest });
                setAcknowledged({ ...conflict });
                onResolveConflict?.();
              }}
            >
              Use latest version
            </Button>
            <Button
              size={phone ? "page-action" : size}
              variant="secondary"
              onClick={() => {
                setAcknowledged({ ...conflict });
                onResolveConflict?.();
              }}
            >
              Keep my draft
            </Button>
          </div>
        </section>
      )}
      <MarkdownEditor
        value={draft.body}
        variant="inline"
        onValueChange={(body) => {
          const cleaned = cleanPaste(body);
          if (cleaned.removed) setSecrets((count) => count + cleaned.removed);
          update({ ...draft, body: cleaned.value });
        }}
        entries={linked}
        className={css.editorBody}
        defaultMode="preview"
      />
      {secrets > 0 && (
        <p className={css.inlineNotice} role="status">
          {secrets} {secrets === 1 ? "secret" : "secrets"} removed from {path}.
          Rotate {secrets === 1 ? "it" : "them"}.
        </p>
      )}
      {(canSetReviewDate || draft.attachment || canAttach) && (
        <div className={css.editorExtras}>
          {canSetReviewDate && (
            <DatePicker
              presentation={phone ? "sheet" : "popover"}
              today={today}
              value={draft.reviewBy ?? null}
              renderTrigger={
                <Button
                  type="button"
                  variant="ghost"
                  className={css.flushGhost}
                  size={size}
                />
              }
              triggerLabel={(date) =>
                date ? `Review by ${date}` : "Review by"
              }
              triggerChildren={(date) =>
                date ? `Review by ${date}` : "Review by…"
              }
              onValueChange={(date) => {
                update({ ...draft, reviewBy: date ?? undefined });
              }}
            />
          )}
          {draft.attachment ? (
            <Button
              type="button"
              size={size}
              className={css.flushGhost}
              variant="ghost"
              onClick={() => {
                update({
                  ...draft,
                  attachment: undefined,
                  attachmentHref: undefined,
                  attachmentFile: undefined,
                  attachedBy: undefined,
                });
              }}
            >
              Remove {draft.attachment}
            </Button>
          ) : canAttach ? (
            <>
              <input
                ref={attachmentInput}
                hidden
                type="file"
                onChange={(event) => {
                  const file = event.target.files?.[0];
                  if (!file) return;
                  update({
                    ...draft,
                    attachment: file.name,
                    attachmentHref: undefined,
                    attachmentFile: file,
                    attachedBy: undefined,
                  });
                }}
              />
              <Button
                type="button"
                size={size}
                className={css.flushGhost}
                variant="ghost"
                onClick={() => attachmentInput.current?.click()}
              >
                Attach a file
              </Button>
            </>
          ) : null}
        </div>
      )}
      {error && (
        <p className={css.inlineNotice} role="alert">
          {error}
        </p>
      )}
    </form>
  );
}
