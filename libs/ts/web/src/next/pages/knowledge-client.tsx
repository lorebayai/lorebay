"use client";

import Link from "next/link";
import { useRouter } from "next/navigation";
import {
  cloneElement,
  useId,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type ComponentProps,
  type ReactElement,
} from "react";

import { Link as UiLink } from "@lorebay/ui/link";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { Notice } from "@lorebay/ui/notice";

import { routePath } from "../../routes";
import type { ResolvedKnowledge } from "../../server/knowledge";
import { newIdempotencyKey } from "../../shell/action-result";
import { ConfirmDialogPresence } from "../../shell/confirm-dialog-presence";
import { copyText } from "../../shell/copy-text";
import type { RouteNavigation } from "../../shell/route-navigation";
import {
  hasDraftChanges,
  ruleImpact,
  type Draft,
} from "../../views/spaces/knowledge/editor/entry-draft";
import {
  EntryConfirmation,
  EntryEditorActions,
  EntryEditorPage,
  EntryHistory,
  type EntryDialog,
} from "../../views/spaces/knowledge/editor/entry-workflow";
import { KnowledgeView } from "../../views/spaces/knowledge/library/knowledge-view";
import {
  entriesIn,
  knowledgeFolderOptions,
  knowledgeHref,
  levelsAt,
  type Folder,
  type KnowledgeOrder,
  type Location,
} from "../../views/spaces/knowledge/library/model";
import {
  editEntryAction,
  writeEntryAction,
  type KnowledgeConflict,
} from "../actions/knowledge";
import { useTasksPhone } from "./tasks-loading";

export interface KnowledgeClientProps {
  scene: {
    namespace: string;
    spaceId: string;
    spaceSlug: string;
    navigation: RouteNavigation;
  };
  webBase: string;
  spaceName: string;
  role: "owner" | "admin" | "contributor" | "viewer" | null;
  resolved: ResolvedKnowledge;
  emptyPrompt: string;
  today: string;
}

type EditorSession = {
  creating: boolean;
  entryPath?: string;
  recordId: string;
  version: number;
  base: Draft;
  draft: Draft;
};

type BannerReceipt = {
  targetPath: string;
  tone: "success" | "warning" | "info";
  title: string;
  detail?: string;
  backHref?: string;
  backLabel?: string;
};

const receiptListeners = new Set<() => void>();
let pendingReceipt: BannerReceipt | undefined;

function setPendingReceipt(next: BannerReceipt | undefined) {
  pendingReceipt = next;
  for (const listener of receiptListeners) listener();
}

function subscribeReceipt(listener: () => void) {
  receiptListeners.add(listener);
  return () => {
    receiptListeners.delete(listener);
  };
}

function usePendingReceipt(currentPath: string): BannerReceipt | undefined {
  const stored = useSyncExternalStore(
    subscribeReceipt,
    () => pendingReceipt,
    () => undefined,
  );
  return stored?.targetPath === currentPath ? stored : undefined;
}

function slugifySegment(value: string): string {
  return value
    .trim()
    .toLowerCase()
    .replace(/[^\p{L}\p{N}._-]+/gu, "-")
    .replace(/-+/g, "-")
    .replace(/^-+|-+$/g, "");
}

function folderLabel(root: Folder, path: readonly string[]): string {
  const names = levelsAt(root, path)
    .slice(1)
    .map(({ name }) => name);
  return names.join(" / ") || "Knowledge";
}

function buildEntryPath(
  root: Folder,
  folderChoice: string,
  name: string,
): string {
  const matched = knowledgeFolderOptions(root).find(
    (option) => option.label === folderChoice,
  );
  const folderPrefix = matched
    ? matched.path.join("/")
    : folderChoice
        .split("/")
        .map(slugifySegment)
        .filter((part) => part && part !== "." && part !== "..")
        .join("/");
  const leaf = slugifySegment(name) || name.trim();
  return folderPrefix ? `${folderPrefix}/${leaf}` : leaf;
}

export function KnowledgeClient(props: KnowledgeClientProps) {
  const { scene, resolved } = props;
  const routeKey = [
    scene.namespace,
    scene.spaceId,
    resolved.mode,
    resolved.path.join("/"),
    resolved.mode === "entry" || resolved.mode === "history"
      ? `${resolved.entry.id}:${String(
          resolved.mode === "history"
            ? resolved.selected
            : (resolved.olderVersion?.viewing ?? ""),
        )}`
      : "",
  ].join("|");

  return <KnowledgeWorkspace key={routeKey} {...props} />;
}

function KnowledgeWorkspace({
  scene,
  webBase,
  spaceName,
  role,
  resolved,
  emptyPrompt,
  today,
}: KnowledgeClientProps) {
  const router = useRouter();
  const phone = useTasksPhone();
  const formId = useId();

  const knowledgeBase = useMemo(
    () =>
      routePath("knowledge", {
        namespace: scene.namespace,
        space: scene.spaceSlug,
      }),
    [scene.namespace, scene.spaceSlug],
  );

  const currentEntry =
    resolved.mode === "entry" || resolved.mode === "history"
      ? resolved.entry
      : undefined;

  const entryHref = useMemo(
    () =>
      currentEntry
        ? knowledgeHref(
            knowledgeBase,
            levelsAt(resolved.root, resolved.path),
            currentEntry,
          )
        : undefined,
    [knowledgeBase, resolved.root, resolved.path, currentEntry],
  );

  const folderHref = useMemo(
    () => knowledgeHref(knowledgeBase, levelsAt(resolved.root, resolved.path)),
    [knowledgeBase, resolved.root, resolved.path],
  );

  const currentUrlPath =
    resolved.mode === "history" && entryHref
      ? `${entryHref}/history`
      : (entryHref ?? folderHref);

  const allEntries = useMemo(() => entriesIn(resolved.root), [resolved.root]);
  const availableEntries = useMemo(
    () => allEntries.filter(({ removed }) => !removed),
    [allEntries],
  );
  const folderOptions = useMemo(
    () => knowledgeFolderOptions(resolved.root).map(({ label }) => label),
    [resolved.root],
  );

  const folderByEntryId = useMemo(() => {
    const map = new Map<string, string>();
    for (const item of allEntries) {
      map.set(item.id, folderLabel(resolved.root, item.canonicalPath ?? []));
    }
    return map;
  }, [allEntries, resolved.root]);

  const entryUrlById = useMemo(() => {
    const map = new Map<string, string>();
    for (const item of allEntries) {
      map.set(
        item.id,
        knowledgeHref(
          knowledgeBase,
          levelsAt(resolved.root, item.canonicalPath ?? []),
          item,
        ),
      );
    }
    return map;
  }, [allEntries, knowledgeBase, resolved.root]);

  const [query, setQuery] = useState("");
  const [order, setOrder] = useState<KnowledgeOrder>("name");
  const [editor, setEditor] = useState<EditorSession | undefined>(undefined);
  const [dialog, setDialog] = useState<EntryDialog | undefined>(undefined);
  const [conflict, setConflict] = useState<KnowledgeConflict["conflict"]>();
  const [receipt, setReceipt] = useState<BannerReceipt | undefined>(undefined);
  const [copiedMessage, setCopiedMessage] = useState<string | undefined>(
    undefined,
  );
  const [manualCopy, setManualCopy] = useState<string | undefined>(undefined);

  const storedReceipt = usePendingReceipt(currentUrlPath);
  const activeReceipt = receipt ?? storedReceipt;

  const attemptRef = useRef<{ marker: string; key: string } | undefined>(
    undefined,
  );

  const canWrite =
    scene.navigation.permissions?.has("write_content") === true &&
    role !== null &&
    role !== "viewer";
  const contributor = role === "contributor";
  const olderVersion =
    resolved.mode === "entry" ? resolved.olderVersion : undefined;
  const canEditHere = canWrite && !olderVersion;
  const impact = ruleImpact(0, 1, "", "");

  const isEmpty =
    resolved.mode === "landing" &&
    resolved.root.entries.length === 0 &&
    resolved.root.folders.length === 0;

  function openCreateEditor() {
    if (!canWrite) return;
    const base: Draft = {
      folder: folderLabel(resolved.root, resolved.path),
      name: "",
      summary: "",
      body: "",
      rule: false,
    };
    setConflict(undefined);
    setDialog(undefined);
    setEditor({
      creating: true,
      recordId: "new",
      version: 1,
      base,
      draft: base,
    });
  }

  function openEditEditor() {
    if (
      !canEditHere ||
      resolved.mode !== "entry" ||
      resolved.entry.removed ||
      resolved.entry.proposed
    ) {
      return;
    }
    const base: Draft = {
      folder: folderLabel(resolved.root, resolved.path),
      name: resolved.entry.name,
      summary: resolved.entry.summary,
      body: resolved.entry.body,
      rule: Boolean(resolved.entry.rule),
    };
    const path = [
      ...resolved.path,
      resolved.entry.slug ?? resolved.entry.id,
    ].join("/");
    setConflict(undefined);
    setDialog(undefined);
    setEditor({
      creating: false,
      entryPath: path,
      recordId: resolved.entry.id,
      version: resolved.version ?? 1,
      base,
      draft: base,
    });
  }

  function idempotencyKeyFor(marker: string): string {
    if (attemptRef.current?.marker === marker) return attemptRef.current.key;
    const key = newIdempotencyKey();
    attemptRef.current = { marker, key };
    return key;
  }

  function handleLocation(next: Location) {
    setPendingReceipt(undefined);
    if (
      next.path.join("/") === resolved.path.join("/") &&
      next.entryId === currentEntry?.id
    ) {
      setOrder(next.order ?? "name");
      return;
    }
    if (next.entryId) {
      const target = allEntries.find((item) => item.id === next.entryId);
      if (target) {
        router.push(
          knowledgeHref(
            knowledgeBase,
            levelsAt(resolved.root, target.canonicalPath ?? next.path),
            target,
          ),
        );
        return;
      }
    }
    router.push(
      knowledgeHref(knowledgeBase, levelsAt(resolved.root, next.path)),
    );
  }

  function handleAction(action: string) {
    if (action === "/new-entry" || action === "/new-folder") {
      openCreateEditor();
      return;
    }
    if (action === "/edit") {
      openEditEditor();
      return;
    }
    if (action === "/history" && entryHref) {
      router.push(`${entryHref}/history`);
      return;
    }
    if (action === "/copy-link" && entryHref) {
      const href = new URL(entryHref, window.location.origin).href;
      void copyText(href).then(
        () => {
          setManualCopy(undefined);
          setCopiedMessage("Link copied");
        },
        () => {
          setManualCopy(href);
          setCopiedMessage(undefined);
        },
      );
      return;
    }
    if (action === "/spaces") {
      router.push(routePath("namespace", { namespace: scene.namespace }));
    }
  }

  const inlineConfirmation = !phone && dialog === "publish";

  const editorActionsProps = editor && {
    phone,
    formId,
    base: editor.base,
    draft: editor.draft,
    contributor,
    restriction: impact.restriction,
    onClose: (dirty: boolean) => {
      if (dirty) setDialog("discard");
      else {
        setEditor(undefined);
        setConflict(undefined);
      }
    },
  };

  const confirmation:
    ReactElement<ComponentProps<typeof EntryConfirmation>> | undefined =
    dialog && editor ? (
      <EntryConfirmation
        {...scene}
        webBase={webBase}
        recordId={editor.recordId}
        revision={editor.version}
        dialog={dialog}
        name={editor.draft.name || editor.base.name || "Entry"}
        base={editor.base}
        draft={editor.draft}
        version={undefined}
        phone={phone}
        contributor={contributor}
        ruleLimit={{ used: 0, max: 1 }}
        onClose={() => {
          setDialog(undefined);
          if (inlineConfirmation) {
            const label = contributor ? "Ask for approval" : "Publish";
            requestAnimationFrame(() => {
              const buttons = document.querySelectorAll<HTMLButtonElement>(
                "[data-knowledge-view] button",
              );
              Array.from(buttons)
                .find(
                  (button) =>
                    button.textContent.trim().startsWith(label) &&
                    !button.disabled,
                )
                ?.focus({ preventScroll: true });
            });
          }
        }}
        onConfirm={async () => {
          if (dialog === "discard") {
            setEditor(undefined);
            setDialog(undefined);
            setConflict(undefined);
            attemptRef.current = undefined;
            return undefined;
          }
          if (dialog !== "publish") return undefined;

          const marker = [
            editor.creating ? "create" : editor.entryPath,
            editor.version,
            editor.draft.folder,
            editor.draft.name,
            editor.draft.summary,
            editor.draft.body,
          ].join("|");
          const idempotencyKey = idempotencyKeyFor(marker);

          const result = editor.creating
            ? await writeEntryAction({
                namespace: scene.namespace,
                space: scene.spaceSlug,
                path: buildEntryPath(
                  resolved.root,
                  editor.draft.folder,
                  editor.draft.name,
                ),
                name: editor.draft.name.trim(),
                summary: editor.draft.summary.trim(),
                content: editor.draft.body,
                idempotencyKey,
              })
            : await (async () => {
                const nameChanged =
                  editor.draft.name.trim() !== editor.base.name.trim();
                const summaryChanged =
                  editor.draft.summary.trim() !== editor.base.summary.trim();
                const bodyChanged = editor.draft.body !== editor.base.body;
                return editEntryAction({
                  namespace: scene.namespace,
                  space: scene.spaceSlug,
                  entry: editor.entryPath ?? editor.recordId,
                  version: editor.version,
                  ...(nameChanged ? { name: editor.draft.name.trim() } : {}),
                  ...(summaryChanged
                    ? { summary: editor.draft.summary.trim() }
                    : {}),
                  ...(bodyChanged ? { content: editor.draft.body } : {}),
                  ...(!nameChanged && !summaryChanged && !bodyChanged
                    ? { content: editor.draft.body }
                    : {}),
                  idempotencyKey,
                });
              })();

          if (!result.ok) {
            if (result.code !== "unavailable") {
              attemptRef.current = undefined;
              return {
                kind: "refused",
                message: result.detail ?? "Lorebay couldn’t save this change.",
              };
            }
            return {
              kind: "unknown",
              message: result.detail,
            };
          }

          attemptRef.current = undefined;

          if (result.value.kind === "conflict") {
            setDialog(undefined);
            setConflict(result.value.conflict);
            const nextVersion = result.value.version;
            setEditor((current) =>
              current ? { ...current, version: nextVersion } : current,
            );
            return undefined;
          }

          if (result.value.kind === "proposed") {
            const { requestKey, removed } = result.value;
            const backHref = editor.creating ? folderHref : entryHref;
            const title = requestKey
              ? `Proposal ${requestKey} sent for approval`
              : "Proposal sent for approval";
            const detail = removed.length > 0 ? removed.join(" ") : undefined;
            setEditor(undefined);
            setDialog(undefined);
            setConflict(undefined);
            setReceipt({
              targetPath: currentUrlPath,
              tone: removed.length > 0 ? "warning" : "success",
              title,
              detail,
              backHref,
              backLabel: editor.creating ? "Back to folder" : "Back to entry",
            });
            router.refresh();
            return undefined;
          }

          const targetHref = routePath("knowledge", {
            namespace: scene.namespace,
            space: scene.spaceSlug,
            path: result.value.path,
          });
          const removed = result.value.removed;
          if (removed.length > 0) {
            const nextReceipt: BannerReceipt = {
              targetPath: targetHref,
              tone: "warning",
              title: removed.join(" "),
            };
            if (targetHref === currentUrlPath) {
              setReceipt(nextReceipt);
            } else {
              setPendingReceipt(nextReceipt);
            }
          } else {
            setPendingReceipt(undefined);
          }
          setEditor(undefined);
          setDialog(undefined);
          setConflict(undefined);
          if (targetHref === currentUrlPath) {
            router.refresh();
          } else {
            router.push(targetHref);
          }
          return undefined;
        }}
      />
    ) : undefined;

  const hasBanner = Boolean(
    (olderVersion && entryHref) ||
    (resolved.mode === "entry" && resolved.ruleNotice && !editor) ||
    activeReceipt ||
    copiedMessage ||
    manualCopy,
  );
  const spaceBanner = hasBanner ? (
    <>
      {olderVersion && entryHref && (
        <Notice tone="info">
          Version {olderVersion.viewing}. Version {olderVersion.latest} is in
          force.{" "}
          <UiLink variant="prose" render={<Link href={entryHref} />}>
            View current version
          </UiLink>
        </Notice>
      )}
      {resolved.mode === "entry" && resolved.ruleNotice && !editor && (
        <Notice tone="info">{resolved.ruleNotice}</Notice>
      )}
      {activeReceipt && (
        <Notice role="status" tone={activeReceipt.tone}>
          {activeReceipt.title}
          {activeReceipt.detail ? ` · ${activeReceipt.detail}` : ""}
          {activeReceipt.backHref &&
            activeReceipt.backHref !== currentUrlPath &&
            activeReceipt.backLabel && (
              <>
                {" "}
                <UiLink
                  variant="prose"
                  render={<Link href={activeReceipt.backHref} />}
                >
                  {activeReceipt.backLabel}
                </UiLink>
              </>
            )}
        </Notice>
      )}
      {copiedMessage && (
        <Notice role="status" tone="success">
          {copiedMessage}
        </Notice>
      )}
      {manualCopy && <ManualCopy value={manualCopy} label="Knowledge link" />}
    </>
  ) : undefined;

  return (
    <>
      <KnowledgeView
        {...scene}
        webBase={webBase}
        root={resolved.root}
        location={{
          path: resolved.path,
          entryId: currentEntry?.id,
          order,
        }}
        query={query}
        phone={phone}
        canReview={false}
        canEdit={canEditHere}
        canFix={false}
        canSeeProposed={
          resolved.mode === "entry" && Boolean(resolved.entry.proposed)
        }
        activity={false}
        empty={isEmpty && !editor}
        canCopyPrompt={canWrite}
        emptyPrompt={emptyPrompt}
        ruleUse={0}
        entryEditDock={
          resolved.mode === "entry" &&
          !olderVersion &&
          !resolved.entry.removed &&
          !resolved.entry.proposed &&
          !editor &&
          !query
        }
        spacePageLayout
        spaceBanner={spaceBanner}
        entryEditor={
          editor ? (
            inlineConfirmation ? (
              confirmation
            ) : (
              <EntryEditorPage
                {...scene}
                webBase={webBase}
                phone={phone}
                formId={formId}
                spaceName={spaceName}
                base={editor.base}
                draft={editor.draft}
                entries={availableEntries}
                folders={folderOptions}
                creating={editor.creating}
                canSetReviewDate={false}
                canMarkRule={false}
                canMove={false}
                impact={impact}
                today={today}
                conflict={conflict}
                onUpdate={(draft) => {
                  setEditor((current) =>
                    current ? { ...current, draft } : current,
                  );
                }}
                folderOf={(id) => folderByEntryId.get(id) ?? "Knowledge"}
                entryHref={(id) => entryUrlById.get(id)}
                actions={
                  phone && dialog
                    ? undefined
                    : editorActionsProps && (
                        <EntryEditorActions {...editorActionsProps} />
                      )
                }
                onDialog={(nextDialog) => {
                  if (
                    nextDialog === "discard" &&
                    !hasDraftChanges(editor.draft, editor.base)
                  ) {
                    setEditor(undefined);
                    setConflict(undefined);
                    return;
                  }
                  setDialog(nextDialog);
                }}
              />
            )
          ) : undefined
        }
        entryHistory={
          resolved.mode === "history" && entryHref ? (
            <EntryHistory
              {...scene}
              webBase={webBase}
              entry={resolved.entry}
              versions={resolved.versions}
              selected={resolved.selected}
              phone={phone}
              canRestore={false}
              asProposal={contributor}
              canErase={false}
              canVoid={() => false}
              disabled={!canWrite}
              onSelect={(version) => {
                const base = `${entryHref}/history`;
                router.push(
                  version === resolved.currentVersion
                    ? base
                    : `${base}?r=${String(version)}`,
                );
              }}
              onBack={() => {
                router.push(entryHref);
              }}
              onDialog={() => {}}
            />
          ) : undefined
        }
        onLocation={handleLocation}
        onQuery={setQuery}
        onAction={handleAction}
        onReview={() => {}}
        onHealth={() => {}}
        onFix={() => {}}
      />
      <ConfirmDialogPresence
        selection={inlineConfirmation ? undefined : confirmation}
        presentation={({ props: { dialog: activeDialog } }) =>
          phone && activeDialog === "discard" ? "sheet" : "dialog"
        }
      >
        {(modal, presence) => cloneElement(modal, { presence })}
      </ConfirmDialogPresence>
    </>
  );
}
