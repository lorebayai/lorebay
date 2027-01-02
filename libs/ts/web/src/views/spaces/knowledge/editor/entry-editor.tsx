"use client";

import { useTranslations } from "#translator";
import {
  clipToScalars,
  foldLetters,
  preserveEdgesWithinLimit,
  scalarLength,
  useFormats,
} from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import { Button } from "@lorebay/ui/button";
import { IconButton } from "@lorebay/ui/icon-button";
import {
  Popover,
  PopoverClose,
  PopoverContent,
  PopoverTitle,
  PopoverTrigger,
} from "@lorebay/ui/popover";
import { ChevronDown, Ellipsis, Folder } from "lucide-react";
import { coverColors, type CoverHue } from "@lorebay/ui/cover";
import { Icon } from "@lorebay/ui/icon";
import { Notice } from "@lorebay/ui/notice";
import { Textarea } from "@lorebay/ui/textarea";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { Input, useScalarLimit } from "@lorebay/ui/input";
import { MarkdownEditor } from "@lorebay/ui/markdown-editor";
import { DatePicker } from "@lorebay/ui/date-picker";
import { DiffView, diffMarkdown } from "@lorebay/ui/diff-view";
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
import { Face, Modal } from "@lorebay/ui/space-list";
import { EntryAttachments } from "@lorebay/ui/reading";
import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { flushSync } from "react-dom";
import {
  InlineUploadRow,
  type InlineUploadState,
} from "../../tasks/task-page/add-file";
import { fileNameKind } from "../../tasks/task-page/files-model";
import { useWebSettings } from "../../../../shell/web-settings";
import {
  attachmentKey,
  cleanPaste,
  customFolderPathSegments,
  draftChanges,
  hasDraftChanges,
  sameEntryPath,
  sameFolderPaths,
  slugifyKnowledgeSegment,
  ruleImpact,
  rebaseDraft,
  type Draft,
  type EntryParts,
} from "./entry-draft";
import { knowledgeRootName } from "../review/review-model";
import type { Entry, KnowledgeFolderOption } from "../library/model";
import {
  markdownLinks,
  resolveMarkdownEntryLink,
  type MarkdownEntryLink,
} from "@lorebay/ui/markdown-view";
import css from "./entry-editor.module.css";

const optionKey = (path: readonly string[]) => `path:${path.join("/")}`;
const isolate = (value: string) => `\u2068${value}\u2069`;
const summaryMaxLength = 120;
const summaryWarnLength = 100;
function normalizeTitle(value: string) {
  return value.replace(/[\r\n]+/g, " ");
}

/** The link targets a reader can't follow: neither a web address nor a live linked entry. */
function deadLinks(
  body: string,
  entries: Readonly<Record<string, MarkdownEntryLink>>,
) {
  return [...markdownLinks(body)]
    .map(({ target }) => target)
    .filter((target) => {
      if (/^https?:\/\//i.test(target)) return false;
      if (target.startsWith("entry:"))
        return !resolveMarkdownEntryLink(
          entries,
          target.slice("entry:".length),
        );
      return true;
    });
}

type ConflictPart = "path" | "name" | "summary" | "rule" | "folder";
type EditablePart = "name" | "summary" | "rule" | "folder" | "body";

const editableParts: readonly EditablePart[] = [
  "name",
  "summary",
  "rule",
  "folder",
  "body",
];

function conflictFields(t: Translate, initial: Draft, latest: EntryParts) {
  const kind = (rule?: boolean) =>
    rule
      ? t("web.library.editor.kindRule")
      : t("web.library.editor.kindReference");
  const path = initial.path ?? latest.path;
  const samePath = path.toLowerCase() === latest.path.toLowerCase();
  const rows: {
    part: ConflictPart;
    label: string;
    before: string;
    after: string;
    ltr?: boolean;
  }[] = [
    ...(samePath
      ? []
      : [
          {
            part: "path" as const,
            label: t("web.library.editor.fieldPath"),
            before: path,
            after: latest.path,
            ltr: true,
          },
        ]),
    ...[
      {
        part: "folder" as const,
        label: t("web.library.editor.fieldFolder"),
        before: initial.folder,
        after: latest.folder,
      },
      {
        part: "name" as const,
        label: t("web.library.editor.fieldTitle"),
        before: initial.name,
        after: latest.name,
      },
      {
        part: "summary" as const,
        label: t("web.library.editor.fieldSummary"),
        before: initial.summary,
        after: latest.summary,
      },
      {
        part: "rule" as const,
        label: t("web.library.editor.fieldKind"),
        before: kind(initial.rule),
        after: kind(latest.rule),
      },
    ].filter(
      ({ part, before, after }) =>
        before !== after && (samePath || part !== "folder"),
    ),
  ];
  return rows;
}

export type EntryConflict = {
  latest: EntryParts;
  who?: string;
  date: string;
  /** Words for a change that isn't a new version of the entry. */
  heading?: string;
  unchanged?: string;
};

function ConflictSection({
  conflict: { latest, who, date, ...words },
  initial,
  draft,
  phone,
  entryLinks,
  onResolve,
}: {
  conflict: EntryConflict;
  initial: Draft;
  draft: Draft;
  phone: boolean;
  entryLinks: Readonly<Record<string, MarkdownEntryLink>>;
  onResolve: (keep: boolean) => void;
}) {
  const t = useTranslations();
  const format = useFormats();
  const diffCells = useWebSettings().forms.diffCells;
  const fields = conflictFields(t, initial, latest);
  const marked = (before: string, after: string) =>
    diffMarkdown(before, after, diffCells).some(
      ({ kind }) => kind !== "unchanged",
    );
  const bodyChanged = marked(initial.body, latest.body);
  const kept = rebaseDraft(draft, initial, latest, true);
  const theirs = draftChanges(kept.base, initial);
  const mine = draftChanges(kept.draft, kept.base);
  // The server takes a folder written in another case for the same folder.
  const moved = (from: Draft, to: Draft) =>
    from.folder.toLowerCase() !== to.folder.toLowerCase();
  const lost = editableParts.filter(
    (part) =>
      theirs[part] &&
      mine[part] &&
      (part !== "folder" ||
        (moved(initial, kept.base) && moved(kept.base, kept.draft))) &&
      (part !== "body" || marked(latest.body, kept.draft.body)),
  );
  const lostWords = lost.map((part) =>
    t("web.library.editor.partName", { part }),
  );
  const firstName = who?.trim().split(/\s+/)[0] || undefined;
  const title =
    words.heading ??
    t("web.library.editor.conflictTitle", {
      hasWho: firstName ? "yes" : "no",
      name: firstName ?? "",
    });
  const description =
    lost.length > 0
      ? t("web.library.editor.conflictReplaces", {
          parts: format.list(lostWords, "and"),
          hasWho: firstName ? "yes" : "no",
          name: firstName ?? "",
        })
      : fields.length > 0 || bodyChanged
        ? t.rich("web.library.editor.conflictKeepBoth", {
            hasWho: who ? "yes" : "no",
            who: who ?? "",
            person: (chunks) => <bdi>{chunks}</bdi>,
          })
        : (words.unchanged ?? t("web.library.editor.conflictUnchanged"));
  const diff =
    lost.length > 0 ? (
      <DiffView
        path={draft.folder}
        title={draft.name}
        entries={entryLinks}
        header="legend"
        surface="embedded"
        className={css.conflictDiff}
        changes={[
          {
            byline: who ? (
              <span className={css.identity}>
                <Face name={who} />
                <span>
                  {who}
                  {date && <span className={css.unbroken}> · {date}</span>}
                </span>
              </span>
            ) : null,
            fields: conflictFields(t, kept.base, {
              ...kept.draft,
              path: latest.path,
              rule: Boolean(kept.draft.rule),
            }).filter(({ part }) => part !== "path" && lost.includes(part)),
            body: lost.includes("body")
              ? { before: latest.body, after: kept.draft.body }
              : undefined,
          },
        ]}
      />
    ) : fields.length > 0 || bodyChanged ? (
      <DiffView
        path={draft.folder}
        title={draft.name}
        entries={entryLinks}
        header="legend"
        surface="embedded"
        className={css.conflictDiff}
        changes={[
          {
            byline: (
              <span className={css.identity}>
                {who && <Face name={who} />}
                <span>
                  {who}
                  <span className={css.unbroken}>
                    {who && " · "}
                    {date}
                  </span>
                </span>
              </span>
            ),
            fields,
            body: bodyChanged
              ? { before: initial.body, after: latest.body }
              : undefined,
          },
        ]}
      />
    ) : undefined;
  return (
    <Modal
      phone={phone}
      size="form"
      scrollBody
      question
      hideClose
      title={title}
      description={description}
      action={
        <>
          <Button
            size={phone ? "touch" : "answer"}
            variant="secondary"
            onClick={() => {
              onResolve(false);
            }}
          >
            {t("web.library.editor.seeOtherText", {
              hasWho: firstName ? "yes" : "no",
              name: firstName ?? "",
            })}
          </Button>
          <Button
            size={phone ? "touch" : "answer"}
            variant="primary"
            data-decision=""
            onClick={() => {
              onResolve(true);
            }}
          >
            {t("web.library.editor.useMine")}
          </Button>
        </>
      }
    >
      {diff}
    </Modal>
  );
}

function RemovedSection({
  removed: { who, date },
  phone,
  onKeepAsNew,
}: {
  removed: { who?: string; date?: string };
  phone: boolean;
  onKeepAsNew: () => void;
}) {
  const t = useTranslations();
  const heading = t("web.library.editor.removedHeading");
  const size = phone ? "page-action" : "lg";
  return (
    <section className={css.conflict} aria-label={heading} role="alert">
      <h2>{heading}</h2>
      <p>
        {t.rich("web.library.editor.removedBody", {
          hasWho: who ? "yes" : "no",
          hasDate: date ? "yes" : "no",
          who: who ?? "",
          date: date ?? "",
          person: (chunks) => (
            <span className={css.inlinePerson}>
              {who && <Face name={who} />}
              <bdi>{chunks}</bdi>
            </span>
          ),
        })}
      </p>
      <div className={css.decisionActions} data-phone={phone || undefined}>
        <Button size={size} variant="primary" onClick={onKeepAsNew}>
          {t("web.library.editor.keepAsNewEntry")}
        </Button>
      </div>
    </section>
  );
}

export function EntryEditor({
  header,
  draft,
  spaceName,
  update,
  initial,
  entries,
  folderOf,
  phone,
  canAttach,
  removedSecrets = 0,
  conflict,
  onResolveConflict,
  onUndoUseLatest,
  mergedBy,
  removed,
  onKeepAsNew,
  availableFolders,
  today,
  entryHref,
  entryLinks,
  impact,
  blocked,
  onConfirm,
  formId,
  creating,
  canSetReviewDate,
  canMarkRule = true,
  namesFolder = false,
  skipDuplicateCheck = false,
  allowUnchanged = false,
  hasSavedDraft = false,
  onDeleteDraft,
  waitingBand,
  attachmentUpload,
  onRetryAttachment,
  onAttachmentChange,
  folderHue = "rules",
}: {
  header?: (title: ReactNode, options: ReactNode) => ReactNode;
  draft: Draft;
  spaceName: string;
  update: (value: Draft) => void;
  initial: Draft;
  entries: readonly Entry[];
  folderOf: (id: string) => string;
  phone: boolean;
  canAttach: boolean;
  removedSecrets?: number;
  conflict?: EntryConflict;
  onResolveConflict?: (keep: boolean) => void;
  onUndoUseLatest?: () => void;
  mergedBy?: string;
  removed?: { who?: string; date?: string };
  onKeepAsNew?: () => void;
  availableFolders: readonly (string | KnowledgeFolderOption)[];
  today: string;
  entryHref: (id: string) => string | undefined;
  entryLinks?: Readonly<Record<string, MarkdownEntryLink>>;
  impact: ReturnType<typeof ruleImpact>;
  blocked?: string;
  onConfirm: (draft: Draft) => void;
  formId: string;
  creating: boolean;
  canSetReviewDate: boolean;
  canMarkRule?: boolean;
  /** Opens with the field for a new folder's name. */
  namesFolder?: boolean;
  /** Lets a retry whose first try got no answer reach the server. */
  skipDuplicateCheck?: boolean;
  allowUnchanged?: boolean;
  hasSavedDraft?: boolean;
  onDeleteDraft?: () => void;
  waitingBand?: ReactNode;
  attachmentUpload?: InlineUploadState;
  onRetryAttachment?: () => void;
  onAttachmentChange?: (file?: File) => void;
  folderHue?: CoverHue;
}) {
  const t = useTranslations();
  const format = useFormats();
  const [mode, setMode] = useState<"write" | "preview">("write");
  const [formatting, setFormatting] = useState(false);
  const [optionsOpen, setOptionsOpen] = useState(false);
  const newFolderInput = useRef<HTMLInputElement>(null);
  const focusNewFolder = useRef(false);
  const summaryLimit = useScalarLimit(
    draft.summary,
    summaryMaxLength,
    (summary) => {
      update({ ...draft, summary });
    },
  );
  const folderInBody = !header || creating;
  const [secrets, setSecrets] = useState(removedSecrets);
  const [refusal, setRefusal] = useState<{ reason: string }>();
  const alert = useRef<HTMLParagraphElement>(null);
  useLayoutEffect(() => {
    // Centered, so that a phone's action bar never covers the reason.
    alert.current?.scrollIntoView({ block: "center" });
  }, [refusal]);
  const refuse = (reason: string) => {
    setRefusal({ reason });
  };
  const [customFolders, setCustomFolders] = useState<string[]>([]);
  const [newFolder, setNewFolder] = useState(() =>
    namesFolder &&
    draft.folder !== initial.folder &&
    !availableFolders.some((item) =>
      typeof item === "string"
        ? item === draft.folder
        : item.label === draft.folder,
    )
      ? draft.folder
      : "",
  );
  const [namingFolder, setNamingFolder] = useState(namesFolder);
  const baseOptions = availableFolders.map((item) =>
    typeof item === "string"
      ? { key: item, label: item, name: undefined, path: undefined }
      : {
          key: optionKey(item.path),
          label: item.label,
          name: item.name,
          path: item.path,
        },
  );
  const folderOptions = [
    ...baseOptions,
    ...customFolders
      .filter(
        (name) =>
          !baseOptions.some((option) => option.label === name && !option.path),
      )
      .map((name) => ({
        key: `custom:${name}`,
        label: name,
        name: undefined,
        path: undefined,
      })),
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
  const selectedOption = folderOptions.find(
    (option) => option.key === selectedFolderKey,
  );
  const selectedFolderName =
    selectedOption?.name ??
    draft.folderPath?.at(-1) ??
    draft.folder.split(/\s*\/\s*/).at(-1) ??
    draft.folder;
  const fullFolderLabel = selectedOption?.label ?? draft.folder;
  const attachmentInput = useRef<HTMLInputElement>(null);
  const optionsTrigger = useRef<HTMLButtonElement>(null);
  const placementId = useId();
  const size = phone ? "touch" : "lg";
  const showLimit = canMarkRule && (draft.rule || initial.rule);
  const path = draft.folder + " › " + draft.name;
  const folderEntries = creating
    ? entries
        .filter(({ id, proposed, canonicalPath }) => {
          if (proposed) return false;
          if (draft.folderPath !== undefined && canonicalPath !== undefined) {
            return sameFolderPaths(canonicalPath, draft.folderPath, true);
          }
          return folderOf(id) === draft.folder;
        })
        .map(({ name }) => name)
        .sort(format.compare)
    : [];
  const before = folderEntries.findLast(
    (name) => format.compare(name, draft.name) <= 0,
  );
  const after = folderEntries.find(
    (name) => format.compare(name, draft.name) > 0,
  );
  const placement = t.rich("web.library.editor.placement", {
    kind:
      before && after
        ? "between"
        : before
          ? "after"
          : after
            ? "before"
            : "first",
    before: before ?? "",
    after: after ?? "",
    first: (chunks) => <bdi>{chunks}</bdi>,
    second: (chunks) => <bdi>{chunks}</bdi>,
  });
  const words = foldLetters(`${draft.name} ${draft.summary}`)
    .split(/[^\p{L}\p{N}]+/u)
    .filter((word) => word.length >= 4);
  const similar = creating
    ? entries
        .filter(({ proposed }) => !proposed)
        .map((entry) => ({
          entry,
          matches: words.filter((word) =>
            foldLetters(`${entry.name} ${entry.summary}`).includes(word),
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
      ? [
          {
            slug: id,
            name,
            path: folderOf(id),
            href: new URL(href, "https://lorebay.example.com").pathname,
          },
        ]
      : [];
  });
  const markdownLinks =
    entryLinks ??
    Object.fromEntries(
      linked.map(({ slug, name, path, href }) => [
        slug,
        { href, title: `${path} › ${name}` },
      ]),
    );

  const unfollowable = deadLinks(draft.body, markdownLinks);

  const titleField = (
    <label className={css.titleField}>
      <VisuallyHidden>{t("web.library.editor.titleLabel")}</VisuallyHidden>
      <Textarea
        variant="document-title"
        data-draft-title=""
        rows={1}
        maxRows={6}
        aria-required
        value={draft.name}
        placeholder={t("web.library.editor.titlePlaceholder")}
        onChange={(event) => {
          update({
            ...draft,
            name: normalizeTitle(event.target.value),
          });
        }}
      />
    </label>
  );

  const folderChoice = (
    <div className={css.editorChoice}>
      <Select
        presentation={phone ? "sheet" : "popover"}
        value={selectedFolderKey || null}
        onValueChange={(value) => {
          if (value === "new") {
            setNewFolder("");
            setNamingFolder(true);
            update({ ...draft, folder: "", folderPath: undefined });
            if (!folderInBody) {
              focusNewFolder.current = true;
              setOptionsOpen(false);
            }
          } else if (typeof value === "string") {
            const picked = folderOptions.find((option) => option.key === value);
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
        <SelectLabel>
          {creating ? (
            <VisuallyHidden>
              {t("web.library.editor.folderLabel")}
            </VisuallyHidden>
          ) : (
            t("web.library.editor.folderLabel")
          )}
        </SelectLabel>
        <SelectTrigger
          variant={creating && folderInBody ? "row" : "field"}
          size={creating && folderInBody ? undefined : "lg"}
          leading={
            creating && folderInBody ? (
              !namingFolder && draft.folder.trim() ? (
                <span
                  className={[css.folderSwatch, coverColors(folderHue)].join(
                    " ",
                  )}
                  aria-hidden="true"
                />
              ) : (
                <Icon icon={Folder} size="sm" />
              )
            ) : undefined
          }
          className={
            creating && folderInBody
              ? css.folderChoiceTrigger
              : css.editorChoiceTrigger
          }
          aria-describedby={
            creating &&
            draft.name.trim() &&
            draft.folder.trim() &&
            !namingFolder
              ? placementId
              : undefined
          }
        >
          <SelectValue placeholder={t("web.library.editor.folderPlaceholder")}>
            {namingFolder ? (
              t("web.library.editor.newFolderOption")
            ) : draft.folder.trim() ? (
              <span
                title={
                  fullFolderLabel !== selectedFolderName
                    ? isolate(fullFolderLabel)
                    : undefined
                }
              >
                {creating
                  ? t("web.library.editor.folderIn", {
                      folder: selectedFolderName,
                    })
                  : selectedFolderName}
              </span>
            ) : undefined}
          </SelectValue>
        </SelectTrigger>
        <SelectContent className={css.sheetInset}>
          <SelectList>
            {folderOptions.map((option) => (
              <SelectItem key={option.key} value={option.key}>
                {(labelCounts.get(option.label) ?? 0) > 1 && option.path?.length
                  ? `${option.label} (${option.path.join("/")})`
                  : option.label}
              </SelectItem>
            ))}
            <SelectItem value="new">
              {t("web.library.editor.newFolderOption")}
            </SelectItem>
          </SelectList>
        </SelectContent>
      </Select>
    </div>
  );
  const kindChoice = canMarkRule && (
    <div className={css.editorChoice}>
      <Select
        presentation={phone ? "sheet" : "popover"}
        value={draft.rule ? "rule" : "reference"}
        onValueChange={(value) => {
          if (typeof value === "string")
            update({ ...draft, rule: value === "rule" });
        }}
      >
        <SelectLabel>{t("web.library.editor.kindLabel")}</SelectLabel>
        <SelectTrigger size="lg" className={css.editorChoiceTrigger}>
          <SelectValue>
            {draft.rule
              ? t("web.library.editor.kindRule")
              : t("web.library.editor.kindReference")}
          </SelectValue>
        </SelectTrigger>
        <SelectContent className={css.sheetInset}>
          <SelectList>
            <SelectItem value="reference">
              {t("web.library.editor.kindReference")}
            </SelectItem>
            <SelectItem value="rule">
              {t("web.library.editor.kindRule")}
            </SelectItem>
          </SelectList>
        </SelectContent>
      </Select>
    </div>
  );
  const uploading = attachmentUpload?.phase === "sending";
  const attachmentsRef = useRef<HTMLDivElement>(null);
  const attachButton = useRef<HTMLButtonElement>(null);
  const removeFileAt = (index: number, remove: Partial<Draft>) => {
    const list = attachmentsRef.current;
    const rows = list?.querySelectorAll<HTMLElement>("[data-file-row]") ?? [];
    const current = rows[index];
    const next = current?.nextElementSibling as HTMLElement | null;
    const previous = current?.previousElementSibling as HTMLElement | null;
    flushSync(() => {
      update({ ...draft, ...remove });
    });
    // The pressed row is gone; move focus to the next remaining row before falling back.
    const target = next?.isConnected
      ? next
      : previous?.isConnected
        ? previous
        : null;
    (
      target?.querySelector<HTMLElement>(
        'button:not([tabindex="-1"]), a[href]',
      ) ??
      optionsTrigger.current ??
      attachButton.current
    )?.focus();
  };
  const savedFiles = draft.attachments ?? [];
  const attachesFile = canAttach && !draft.attachmentFile && !uploading;
  const extraControls = (canSetReviewDate || attachesFile) && (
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
            date
              ? t("web.library.editor.reviewByDate", { date })
              : t("web.library.editor.reviewBy")
          }
          triggerChildren={(date) =>
            date
              ? t("web.library.editor.reviewByDate", { date })
              : t("web.library.editor.reviewByPlaceholder")
          }
          onValueChange={(date) => {
            update({ ...draft, reviewBy: date ?? undefined });
          }}
        />
      )}
      {attachesFile && (
        <>
          <input
            ref={attachmentInput}
            hidden
            type="file"
            onChange={(event) => {
              const file = event.target.files?.[0];
              if (!file) return;
              setOptionsOpen(false);
              onAttachmentChange?.(file);
              update({ ...draft, attachmentFile: file });
              event.target.value = "";
            }}
          />
          <Button
            ref={attachButton}
            type="button"
            size={size}
            className={css.flushGhost}
            variant="ghost"
            disabled={uploading}
            onClick={() => attachmentInput.current?.click()}
          >
            {t("web.library.editor.attachFile")}
          </Button>
        </>
      )}
    </div>
  );
  const editorOptions = (
    <Popover
      presentation={phone ? "sheet" : "popover"}
      open={optionsOpen}
      onOpenChange={setOptionsOpen}
      onOpenChangeComplete={(open) => {
        if (!open && focusNewFolder.current) {
          focusNewFolder.current = false;
          newFolderInput.current?.focus();
        }
      }}
    >
      <PopoverTrigger
        render={
          <IconButton
            ref={optionsTrigger}
            className={css.editorMore}
            icon={Ellipsis}
            label={t("web.library.editor.more")}
            size={phone ? "touch" : "page-action"}
          />
        }
      />
      <PopoverContent align="end" className={css.optionsPanel}>
        {phone ? (
          <PopoverTitle>{t("web.library.editor.more")}</PopoverTitle>
        ) : (
          <VisuallyHidden>
            <PopoverTitle>{t("web.library.editor.more")}</PopoverTitle>
          </VisuallyHidden>
        )}
        {!folderInBody && folderChoice}
        {kindChoice}
        <PopoverClose
          render={
            <Button
              variant="ghost"
              size={size}
              onClick={() => {
                setMode(mode === "write" ? "preview" : "write");
              }}
            />
          }
        >
          {t(
            mode === "write"
              ? "web.library.editor.preview"
              : "web.library.editor.write",
          )}
        </PopoverClose>
        {phone && (
          <PopoverClose
            render={
              <Button
                variant="ghost"
                size={size}
                onClick={() => {
                  setMode("write");
                  setFormatting(!formatting);
                }}
              />
            }
          >
            {t(
              formatting
                ? "web.library.editor.hideFormatting"
                : "web.library.editor.showFormatting",
            )}
          </PopoverClose>
        )}
        {extraControls}
        {hasSavedDraft && onDeleteDraft && (
          <PopoverClose
            render={
              <Button variant="ghost" size={size} onClick={onDeleteDraft} />
            }
          >
            {t("web.library.editor.deleteDraft")}
          </PopoverClose>
        )}
      </PopoverContent>
    </Popover>
  );

  return (
    <form
      noValidate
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
        const text =
          field === "name"
            ? normalizeTitle(cleaned.value)
            : cleaned.value.replace(/\r\n?/g, "\n");
        const { selectionStart, selectionEnd, maxLength, value } = target;
        const nextSummaryScalars =
          scalarLength(value.slice(0, selectionStart)) +
          scalarLength(text) +
          scalarLength(value.slice(selectionEnd));
        const exceedsSummary =
          field === "summary" &&
          nextSummaryScalars > summaryMaxLength &&
          nextSummaryScalars >= scalarLength(value);
        if (!cleaned.removed && !exceedsSummary) return;
        event.preventDefault();
        if (cleaned.removed) setSecrets((count) => count + cleaned.removed);
        let insertion: string;
        if (field === "summary") {
          const remaining =
            summaryMaxLength -
            scalarLength(value.slice(0, selectionStart)) -
            scalarLength(value.slice(selectionEnd));
          insertion = clipToScalars(text, remaining);
        } else {
          const available =
            maxLength - (value.length - (selectionEnd - selectionStart));
          const clipped =
            maxLength < 0 ? text : text.slice(0, Math.max(0, available));
          insertion = clipped.isWellFormed()
            ? clipped
            : clipped.slice(0, -1).toWellFormed();
        }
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
        if (!(allowUnchanged || hasDraftChanges(draft, initial)) || blocked)
          return;
        if (!draft.name.trim() || !draft.summary.trim() || !draft.body.trim()) {
          refuse(t("web.library.editor.missingFields"));
          return;
        }
        if (namingFolder && !newFolder.trim()) {
          refuse(t("web.library.editor.missingFolderName"));
          return;
        }
        if (namingFolder && draft.folderPath === undefined) {
          refuse(t("web.library.editor.invalidFolderName"));
          return;
        }
        if (!draft.folder.trim()) {
          refuse(t("web.library.editor.chooseFolder"));
          return;
        }
        // A proposed entry keeps the path it was proposed at, whatever its title.
        const intendedSlug =
          initial.path?.split("/").at(-1)?.toLowerCase() ??
          slugifyKnowledgeSegment(draft.name);
        if (
          !skipDuplicateCheck &&
          ((creating && !initial.path) || !sameEntryPath(draft, initial)) &&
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
          refuse(t("web.library.editor.duplicateTitle"));
          return;
        }
        if (impact.restriction) return;
        if (removed) {
          refuse(t("web.library.editor.resolveRemovedFirst"));
          return;
        }
        if (conflict) {
          refuse(t("web.library.editor.resolveConflictFirst"));
          return;
        }
        setRefusal(undefined);
        const name = cleanPaste(draft.name);
        const summary = cleanPaste(draft.summary);
        if (name.removed + summary.removed) {
          setSecrets((count) => count + name.removed + summary.removed);
          update({ ...draft, name: name.value, summary: summary.value });
          return;
        }
        const composingFrom = summaryLimit.compositionBaseline();
        if (
          scalarLength(draft.summary) > summaryMaxLength &&
          (composingFrom !== null ||
            (draft.summary !== initial.summary &&
              scalarLength(initial.summary) <= summaryMaxLength))
        ) {
          update({
            ...draft,
            summary: preserveEdgesWithinLimit(
              composingFrom ?? "",
              draft.summary,
              summaryMaxLength,
            ),
          });
          return;
        }
        onConfirm(draft);
      }}
    >
      {header?.(titleField, editorOptions)}
      {!header && titleField}
      {waitingBand}
      <div className={css.editorIdentity}>
        {similar.length > 0 && (
          <details className={css.similar}>
            <summary>
              <span>
                {t("web.library.editor.similarCount", {
                  count: similar.length,
                })}
              </span>
              <Icon
                icon={ChevronDown}
                size="sm"
                className={css.similarChevron}
              />
            </summary>
            <ul>
              {similar.map(({ id, name, summary }) => (
                <li key={id}>
                  <strong>{name}</strong>
                  <small>{summary}</small>
                </li>
              ))}
            </ul>
          </details>
        )}
        {folderInBody && folderChoice}
        <label className={css.summaryField}>
          <span>{t("web.library.editor.summaryLabel")}</span>
          <Textarea
            variant="document-summary"
            data-draft-summary=""
            rows={1}
            maxRows={5}
            aria-required
            value={draft.summary}
            placeholder={t("web.library.editor.summaryPlaceholder")}
            {...summaryLimit.composition}
            onChange={(event) => {
              update({
                ...draft,
                summary: summaryLimit.limitChange(event.currentTarget.value),
              });
            }}
          />
        </label>
        <small
          data-hidden={
            scalarLength(draft.summary) < summaryWarnLength || undefined
          }
        >
          {t("web.library.editor.summaryCount", {
            count: format.number(scalarLength(draft.summary)),
            max: format.number(summaryMaxLength),
          })}
        </small>
        {!header && kindChoice}
        {showLimit && (
          <div className={css.rulesSlot}>
            {impact.next >= 80 ? (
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
                {!impact.restriction && (
                  <p>
                    {t.rich("web.library.editor.ruleNote", {
                      space: spaceName,
                      value: (chunks) => <bdi>{chunks}</bdi>,
                    })}
                  </p>
                )}
              </div>
            ) : (
              <p className={css.ruleCaption}>
                {impact.text}
                {draft.rule && (
                  <>
                    {"\u00a0·\u00a0"}
                    {t.rich("web.library.editor.ruleNote", {
                      space: spaceName,
                      value: (chunks) => <bdi>{chunks}</bdi>,
                    })}
                  </>
                )}
              </p>
            )}
          </div>
        )}
        {namingFolder && (
          <div className={css.formGrid}>
            <label className={css.editField}>
              {t("web.library.editor.newFolderName")}
              <Input
                dir="auto"
                ref={newFolderInput}
                value={newFolder}
                onChange={(event) => {
                  const name = event.target.value;
                  setNewFolder(name);
                  // The typed name is the choice, so Publish needs no press of Use folder.
                  update({
                    ...draft,
                    folder: name.trim(),
                    folderPath: customFolderPathSegments(
                      name,
                      knowledgeRootName(t),
                    ),
                  });
                }}
              />
            </label>
            <Button
              variant="secondary"
              size={size}
              disabled={!newFolder.trim()}
              onClick={() => {
                const name = newFolder.trim();
                const customPath = customFolderPathSegments(
                  name,
                  knowledgeRootName(t),
                );
                setCustomFolders((prev) =>
                  prev.includes(name) ? prev : [...prev, name],
                );
                update({ ...draft, folder: name, folderPath: customPath });
                setNamingFolder(false);
              }}
            >
              {t("web.library.editor.useFolder")}
            </Button>
          </div>
        )}
      </div>
      {removed && onKeepAsNew && (
        <RemovedSection
          removed={removed}
          phone={phone}
          onKeepAsNew={() => {
            setRefusal(undefined);
            onKeepAsNew();
          }}
        />
      )}
      {conflict && (
        <ConflictSection
          conflict={conflict}
          initial={initial}
          draft={draft}
          phone={phone}
          entryLinks={markdownLinks}
          onResolve={(keep) => {
            setRefusal(undefined);
            onResolveConflict?.(keep);
          }}
        />
      )}
      {onUndoUseLatest && (
        <Notice
          role="status"
          action={{
            label: t("web.library.editor.undoUseLatest"),
            onClick: onUndoUseLatest,
          }}
        >
          {mergedBy === undefined
            ? t("web.library.editor.usingLatestVersion")
            : t.rich("web.library.editor.mergedVersion", {
                hasWho: mergedBy ? "yes" : "no",
                who: mergedBy,
                person: (chunks) => <bdi>{chunks}</bdi>,
              })}
        </Notice>
      )}
      {mergedBy !== undefined && (
        <DiffView
          path={draft.folder}
          title={draft.name}
          entries={markdownLinks}
          header="legend"
          surface="embedded"
          changes={[
            {
              byline: null,
              fields: conflictFields(t, initial, {
                ...draft,
                path: draft.path ?? "",
                rule: Boolean(draft.rule),
              }),
              body: { before: initial.body, after: draft.body },
            },
          ]}
        />
      )}
      <MarkdownEditor
        value={draft.body}
        variant="inline"
        mode={header ? mode : undefined}
        showTools={!header || !phone || formatting}
        placeholder={t("web.library.editor.bodyPlaceholder")}
        onValueChange={(body) => {
          const cleaned = cleanPaste(body);
          if (cleaned.removed) setSecrets((count) => count + cleaned.removed);
          update({ ...draft, body: cleaned.value });
        }}
        entries={linked}
        entryLinks={markdownLinks}
        className={css.editorBody}
        required
      />
      {(savedFiles.length > 0 || Boolean(draft.attachmentFile)) && (
        <div ref={attachmentsRef}>
          <EntryAttachments
            variant="upload"
            phone={phone}
            uploadRow={
              draft.attachmentFile ? (
                <InlineUploadRow
                  file={draft.attachmentFile}
                  state={attachmentUpload}
                  phone={phone}
                  onRetry={uploading ? undefined : onRetryAttachment}
                  onDismiss={
                    uploading
                      ? undefined
                      : () => {
                          onAttachmentChange?.(undefined);
                          removeFileAt(0, { attachmentFile: undefined });
                        }
                  }
                />
              ) : undefined
            }
            attachments={savedFiles.map((file, index) => ({
              id: attachmentKey(file),
              name: file.name,
              by: file.by,
              date: file.date,
              kind: fileNameKind(file.name),
              removeAction: uploading
                ? undefined
                : {
                    label: t("web.library.editor.removeAttachment", {
                      name: file.name,
                    }),
                    onSelect: () => {
                      removeFileAt((draft.attachmentFile ? 1 : 0) + index, {
                        attachments: savedFiles.filter((kept) => kept !== file),
                      });
                    },
                  },
            }))}
          />
        </div>
      )}
      {/* Notes that come and go as a person types sit below every field. */}
      <div className={css.notes}>
        {creating &&
          draft.name.trim() &&
          draft.folder.trim() &&
          !namingFolder && (
            <p className={css.placement} id={placementId}>
              {placement}
            </p>
          )}
      </div>
      {unfollowable.length > 0 && (
        <p className={css.inlineNotice} role="status">
          {t("web.library.editor.unfollowableLinks", {
            links: format.list(
              unfollowable.map((to) => `“${to}”`),
              "and",
            ),
          })}
        </p>
      )}
      {secrets > 0 && (
        <p className={css.inlineNotice} role="status">
          {t.rich("web.library.editor.secretsRemoved", {
            count: secrets,
            path,
            value: (chunks) => <bdi>{chunks}</bdi>,
          })}{" "}
          {t("web.library.editor.secretsRotate", { count: secrets })}
        </p>
      )}
      {!header && extraControls}
      {refusal && (
        <p ref={alert} className={css.inlineNotice} role="alert">
          {refusal.reason}
        </p>
      )}
    </form>
  );
}
