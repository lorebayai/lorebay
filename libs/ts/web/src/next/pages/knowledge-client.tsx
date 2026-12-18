"use client";

import Link from "next/link";
import { useRouter } from "next/navigation";
import {
  cloneElement,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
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
import { useAppNavigate } from "../../shell/navigation";
import {
  basedRouteHref,
  followRouteLink,
  type RouteNavigation,
} from "../../shell/route-navigation";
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
import { usePhone } from "./use-phone";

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
  id: number;
  targetPath: string;
  tone: "success" | "warning" | "info";
  title: string;
  detail?: string;
  backHref?: string;
  backLabel?: string;
};

let receiptSeq = 0;
let pendingReceipt: BannerReceipt | undefined;

function receiptPathKey(target: string): string {
  try {
    return new URL(target, "https://lorebay.example.com").pathname
      .replace(/\/+$/u, "")
      .toLowerCase();
  } catch {
    return target.replace(/\/+$/u, "").toLowerCase();
  }
}

function takeMatchingPendingReceipt(
  currentUrlPath: string,
): BannerReceipt | undefined {
  if (!pendingReceipt) return undefined;
  return pendingReceipt.targetPath === receiptPathKey(currentUrlPath)
    ? pendingReceipt
    : undefined;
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
  draft: Pick<Draft, "folder" | "folderPath" | "name">,
): { ok: true; path: string } | { ok: false; error: string } {
  let folderPrefix = "";
  if (draft.folderPath !== undefined) {
    folderPrefix = draft.folderPath.join("/");
  } else if (draft.folder.trim() && draft.folder.trim() !== "Knowledge") {
    const rawParts = draft.folder
      .split("/")
      .map((part) => part.trim())
      .filter(Boolean);
    const cleanParts = rawParts.map(slugifySegment);
    if (
      rawParts.length === 0 ||
      cleanParts.some((part) => !part || part === "." || part === "..")
    ) {
      return {
        ok: false,
        error: "Enter a folder name using letters or numbers.",
      };
    }
    folderPrefix = cleanParts.join("/");
  }
  const leaf = slugifySegment(draft.name);
  if (!leaf || leaf === "." || leaf === "..") {
    return {
      ok: false,
      error: "Enter a title using letters or numbers.",
    };
  }
  return { ok: true, path: folderPrefix ? `${folderPrefix}/${leaf}` : leaf };
}

export function KnowledgeClient(props: KnowledgeClientProps) {
  const { scene, resolved } = props;
  const routeKey = [
    scene.namespace,
    scene.spaceId,
    resolved.mode,
    resolved.path.join("/"),
    resolved.mode === "entry" || resolved.mode === "history"
      ? `${(resolved.entry.slug ?? resolved.entry.id).toLowerCase()}:${String(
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
  today,
}: KnowledgeClientProps) {
  const router = useRouter();
  const navigate = useAppNavigate();
  const phone = usePhone();
  const formId = useId();

  const knowledgeBase = useMemo(
    () =>
      basedRouteHref(webBase, "knowledge", {
        namespace: scene.namespace,
        space: scene.spaceSlug,
      }) ??
      routePath("knowledge", {
        namespace: scene.namespace,
        space: scene.spaceSlug,
      }),
    [webBase, scene.namespace, scene.spaceSlug],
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
    () => knowledgeFolderOptions(resolved.root),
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
  const [pendingLocation, setPendingLocation] = useState<Location | undefined>(
    undefined,
  );
  const [receipt, setReceipt] = useState<BannerReceipt | undefined>(() =>
    takeMatchingPendingReceipt(currentUrlPath),
  );
  const [copiedMessage, setCopiedMessage] = useState<string | undefined>(
    undefined,
  );
  const [manualCopy, setManualCopy] = useState<string | undefined>(undefined);

  useEffect(() => {
    if (receipt && pendingReceipt?.id === receipt.id) {
      pendingReceipt = undefined;
    }
  }, [receipt]);

  const attemptRef = useRef<{ marker: string; key: string } | undefined>(
    undefined,
  );
  const latestEditorRef = useRef(editor);
  useEffect(() => {
    latestEditorRef.current = editor;
  }, [editor]);

  const canWrite =
    scene.navigation.permissions?.has("write_content") === true &&
    role !== null &&
    role !== "viewer";
  const contributor = role === "contributor";
  const olderVersion =
    resolved.mode === "entry" ? resolved.olderVersion : undefined;
  const canEditHere = canWrite && !olderVersion;
  const impact = ruleImpact(0, 0, "", "");

  const isEmpty =
    resolved.mode === "landing" &&
    resolved.root.entries.length === 0 &&
    resolved.root.folders.length === 0;

  function openCreateEditor() {
    if (!canWrite) return;
    const base: Draft = {
      folder: folderLabel(resolved.root, resolved.path),
      folderPath: [...resolved.path],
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
      folderPath: [...resolved.path],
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

  function navigateToLocation(next: Location) {
    pendingReceipt = undefined;
    const samePath = next.path.join("/") === resolved.path.join("/");
    const sameEntry = next.entryId === currentEntry?.id;
    if (samePath && sameEntry) {
      if (editor) {
        setEditor(undefined);
        setConflict(undefined);
        if (next.order !== undefined) setOrder(next.order);
        return;
      }
      if (resolved.mode !== "history" && !olderVersion) {
        setOrder(next.order ?? "name");
        return;
      }
    }
    if (next.entryId) {
      const target = allEntries.find((item) => item.id === next.entryId);
      if (target) {
        navigate(
          knowledgeHref(
            knowledgeBase,
            levelsAt(resolved.root, target.canonicalPath ?? next.path),
            target,
          ),
        );
        return;
      }
    }
    navigate(knowledgeHref(knowledgeBase, levelsAt(resolved.root, next.path)));
  }

  function handleLocation(next: Location) {
    if (editor && hasDraftChanges(editor.draft, editor.base)) {
      setPendingLocation(next);
      setDialog("discard");
      return;
    }
    navigateToLocation(next);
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
      navigate(`${entryHref}/history`);
      return;
    }
    if (action === "/copy-link" && entryHref) {
      const href = /^https?:\/\//iu.test(entryHref)
        ? entryHref
        : new URL(entryHref, window.location.origin).href;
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
      navigate(
        basedRouteHref(webBase, "namespace", {
          namespace: scene.namespace,
        }) ?? routePath("namespace", { namespace: scene.namespace }),
      );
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
        ruleLimit={{ used: 0, max: 0 }}
        onClose={() => {
          setDialog(undefined);
          setPendingLocation(undefined);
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
            const nextLocation = pendingLocation;
            setPendingLocation(undefined);
            setEditor(undefined);
            setDialog(undefined);
            setConflict(undefined);
            attemptRef.current = undefined;
            if (nextLocation) navigateToLocation(nextLocation);
            return undefined;
          }
          if (dialog !== "publish") return undefined;

          const submitted = editor;
          const isSameSession = (
            current: EditorSession | undefined,
            expected: EditorSession,
          ) =>
            Boolean(
              current &&
              current.creating === expected.creating &&
              current.recordId === expected.recordId &&
              current.version === expected.version,
            );
          const isUnchangedDraft = (
            current: EditorSession | undefined,
            expected: EditorSession,
          ) =>
            Boolean(
              current &&
              isSameSession(current, expected) &&
              !hasDraftChanges(current.draft, expected.draft),
            );

          const marker = [
            submitted.creating ? "create" : submitted.recordId,
            submitted.version,
            (submitted.draft.folderPath ?? [submitted.draft.folder]).join("/"),
            submitted.draft.name,
            submitted.draft.summary,
            submitted.draft.body,
          ].join("|");
          const idempotencyKey = idempotencyKeyFor(marker);

          let writePath = "";
          if (submitted.creating) {
            const built = buildEntryPath(submitted.draft);
            if (!built.ok) {
              return { kind: "refused", message: built.error };
            }
            writePath = built.path;
          }

          const nameChanged =
            submitted.draft.name.trim() !== submitted.base.name.trim();
          const summaryChanged =
            submitted.draft.summary.trim() !== submitted.base.summary.trim();
          const bodyChanged = submitted.draft.body !== submitted.base.body;
          if (
            !submitted.creating &&
            !nameChanged &&
            !summaryChanged &&
            !bodyChanged
          ) {
            return {
              kind: "refused",
              message: "Change the title, summary, or body before saving.",
            };
          }

          const result = submitted.creating
            ? await writeEntryAction({
                namespace: scene.namespace,
                space: scene.spaceSlug,
                path: writePath,
                name: submitted.draft.name.trim(),
                summary: submitted.draft.summary.trim(),
                content: submitted.draft.body,
                idempotencyKey,
              })
            : await editEntryAction({
                namespace: scene.namespace,
                space: scene.spaceSlug,
                entry: submitted.recordId,
                version: submitted.version,
                ...(nameChanged ? { name: submitted.draft.name.trim() } : {}),
                ...(summaryChanged
                  ? { summary: submitted.draft.summary.trim() }
                  : {}),
                ...(bodyChanged ? { content: submitted.draft.body } : {}),
                idempotencyKey,
              });

          if (!result.ok) {
            if (!isSameSession(latestEditorRef.current, submitted)) {
              return undefined;
            }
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
            const current = latestEditorRef.current;
            if (!isSameSession(current, submitted)) return undefined;
            setDialog(undefined);
            setConflict(result.value.conflict);
            const nextVersion = result.value.version;
            setEditor((active) =>
              isSameSession(active, submitted) && active
                ? { ...active, version: nextVersion }
                : active,
            );
            return undefined;
          }

          if (result.value.kind === "proposed") {
            const { removed } = result.value;
            const unchanged = isUnchangedDraft(
              latestEditorRef.current,
              submitted,
            );
            const backHref = submitted.creating ? folderHref : entryHref;
            const title =
              "Sent for approval. Readers still see the current version.";
            const detail = removed.length > 0 ? removed.join(" ") : undefined;
            if (unchanged) {
              setEditor(undefined);
              setDialog(undefined);
              setConflict(undefined);
            }
            setReceipt({
              id: ++receiptSeq,
              targetPath: receiptPathKey(currentUrlPath),
              tone: removed.length > 0 ? "warning" : "success",
              title,
              detail,
              backHref,
              backLabel: submitted.creating
                ? "Back to folder"
                : "Back to entry",
            });
            router.refresh();
            return undefined;
          }

          const current = latestEditorRef.current;
          const unchanged = isUnchangedDraft(current, submitted);
          if (!unchanged) {
            if (isSameSession(current, submitted)) {
              const saved = result.value;
              setEditor((active) =>
                isSameSession(active, submitted) && active
                  ? {
                      ...active,
                      creating: false,
                      entryPath: saved.path,
                      recordId: saved.id,
                      version: saved.version,
                      base: submitted.draft,
                    }
                  : active,
              );
              setConflict(undefined);
              setReceipt({
                id: ++receiptSeq,
                targetPath: receiptPathKey(currentUrlPath),
                tone: saved.removed.length > 0 ? "warning" : "success",
                title:
                  saved.removed.length > 0
                    ? saved.removed.join(" ")
                    : "Saved earlier version. Your newer edits stay in the editor.",
              });
            } else {
              pendingReceipt = undefined;
            }
            router.refresh();
            return undefined;
          }

          const targetHref =
            basedRouteHref(webBase, "knowledge", {
              namespace: scene.namespace,
              space: scene.spaceSlug,
              path: result.value.path,
            }) ??
            routePath("knowledge", {
              namespace: scene.namespace,
              space: scene.spaceSlug,
              path: result.value.path,
            });
          const removed = result.value.removed;
          const targetKey = receiptPathKey(targetHref);
          const sameDestination = targetKey === receiptPathKey(currentUrlPath);
          if (removed.length > 0) {
            const nextReceipt: BannerReceipt = {
              id: ++receiptSeq,
              targetPath: targetKey,
              tone: "warning",
              title: removed.join(" "),
            };
            if (sameDestination) {
              setReceipt(nextReceipt);
            } else {
              pendingReceipt = nextReceipt;
            }
          } else {
            pendingReceipt = undefined;
          }
          setEditor(undefined);
          setDialog(undefined);
          setConflict(undefined);
          if (sameDestination) {
            router.refresh();
          } else {
            navigate(targetHref);
          }
          return undefined;
        }}
      />
    ) : undefined;

  const hasBanner = Boolean(
    (olderVersion && entryHref) || receipt || copiedMessage || manualCopy,
  );
  const spaceBanner = hasBanner ? (
    <>
      {olderVersion && entryHref && (
        <Notice variant="tinted" tone="info">
          Version {olderVersion.viewing}. Version {olderVersion.latest} is in
          force.{" "}
          <UiLink
            variant="prose"
            render={<Link href={entryHref} />}
            onClick={(event) => {
              followRouteLink(event, entryHref, navigate);
            }}
          >
            View current version
          </UiLink>
        </Notice>
      )}
      {receipt && (
        <Notice role="status" tone={receipt.tone}>
          {receipt.title}
          {receipt.detail ? ` · ${receipt.detail}` : ""}
          {receipt.backHref &&
            receiptPathKey(receipt.backHref) !==
              receiptPathKey(currentUrlPath) &&
            receipt.backLabel && (
              <>
                {" "}
                <UiLink
                  variant="prose"
                  render={<Link href={receipt.backHref} />}
                  onClick={(event) => {
                    if (receipt.backHref) {
                      followRouteLink(event, receipt.backHref, navigate);
                    }
                  }}
                >
                  {receipt.backLabel}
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
        spaceName={spaceName}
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
                // TODO(#718): Remove once Move lands in Entry editor.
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
                navigate(
                  version === resolved.currentVersion
                    ? base
                    : `${base}?r=${String(version)}`,
                );
              }}
              onBack={() => {
                navigate(entryHref);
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
