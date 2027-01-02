import { useTranslations } from "#translator";
import { ChevronRight, RotateCcw } from "lucide-react";
import { Button } from "@lorebay/ui/button";
import { useEffect, useState, type ReactNode } from "react";
import type { PageWidget } from "@lorebay/ui/widget-grid";

import css from "./space-content.module.css";

export type SpaceLayout = {
  items: readonly PageWidget[];
  onEdit?: () => void;
  editor?: {
    afterToolbar?: ReactNode;
    onVersions?: () => void;
    template?: string;
    /** A new one starts the draft over from `items`. */
    session?: string | number;
    saving?: boolean;
    saveDisabled?: boolean;
    cancel: () => void;
    onDraftKinds?: (kinds: readonly string[]) => void;
    /** `replaced`: a template was picked or reset to since the draft started. */
    save: (
      items: readonly PageWidget[],
      template: string | undefined,
      replaced: boolean,
    ) => void;
    conflict?: {
      title: string;
      dismiss: () => void;
      latest: () => void;
      overwrite: (
        items: readonly PageWidget[],
        template: string | undefined,
        replaced: boolean,
      ) => void;
    };
    catalog?: {
      widgets: readonly { id: string; title: string }[];
      templates: readonly {
        id: string;
        name: string;
        description: string;
        items: readonly PageWidget[];
      }[];
    };
  };
};
type SpaceLayoutState = Pick<SpaceLayout, "items" | "onEdit"> & {
  edit?: {
    items: readonly PageWidget[];
    afterToolbar?: ReactNode;
    onItemsChange: (items: PageWidget[]) => void;
    saving?: boolean;
    saveDisabled?: boolean;
    onCancel: () => void;
    onSave: () => void;
    conflict?: {
      title: string;
      onDismiss: () => void;
      onUseLatest: () => void;
      onSaveMine: () => void;
    };
  };
  removed?: readonly PageWidget[];
  template?: string;
  applyTemplate?: (id: string) => void;
  resetTemplate?: () => void;
  toggleWidget?: (id: string, on: boolean, index?: number) => void;
};

export function useSpaceLayout(
  layout: SpaceLayout,
  versionsReleased: boolean,
): SpaceLayoutState {
  const t = useTranslations();
  const editor = layout.editor;
  const session = editor ? (editor.session ?? "") : null;
  const [started, setStarted] = useState(session);
  const [draft, setDraft] = useState(layout.items);
  const [template, setTemplate] = useState(editor?.template);
  const [replaced, setReplaced] = useState(false);
  const [removed, setRemoved] = useState<Readonly<Record<string, PageWidget>>>(
    {},
  );
  if (started !== session) {
    setStarted(session);
    setDraft(layout.items);
    setTemplate(editor?.template);
    setReplaced(false);
    setRemoved({});
  }
  const isEditing = Boolean(editor);
  const draftKindsKey = editor
    ? [...new Set(draft.map(({ kind }) => kind))].sort().join(",")
    : "";
  const onDraftKinds = editor?.onDraftKinds;
  useEffect(() => {
    if (isEditing && onDraftKinds)
      onDraftKinds(draftKindsKey ? draftKindsKey.split(",") : []);
  }, [isEditing, draftKindsKey, onDraftKinds]);
  if (!editor) return { items: layout.items, onEdit: layout.onEdit };
  const catalog = editor.catalog;
  function applyTemplate(id: string) {
    const next = catalog?.templates.find((t) => t.id === id);
    if (next) {
      setTemplate(next.id);
      setDraft(next.items);
      setReplaced(true);
      setRemoved({});
    }
  }
  function toggleWidget(id: string, on: boolean, index?: number) {
    if (on) {
      const kind = id.replace(/^off:/u, "");
      const remembered = removed[id];
      if (remembered) {
        setDraft((rows) => {
          if (rows.some((row) => row.id === remembered.id)) return rows;
          const next = [...rows];
          const at = Math.min(index ?? next.length, next.length);
          next.splice(at, 0, remembered);
          return next;
        });
        setRemoved((current) =>
          Object.fromEntries(
            Object.entries(current).filter(([key]) => key !== id),
          ),
        );
        return;
      }
      setDraft((rows) =>
        rows.some((row) => row.kind === kind)
          ? rows
          : [
              ...rows,
              {
                id: `${kind}-${crypto.randomUUID()}`,
                kind,
                size: "M" as const,
              },
            ],
      );
    } else {
      const index = draft.findIndex((item) => item.id === id);
      const found = index >= 0 ? draft[index] : undefined;
      if (found) {
        setRemoved((current) => ({
          ...current,
          [id]: found,
        }));
      }
      setDraft((rows) => rows.filter((item) => item.id !== id));
    }
  }
  // A layout saved from a template that isn't offered has nothing to go back to.
  const own = catalog?.templates.find((t) => t.id === template);
  const reset = own
    ? () => {
        applyTemplate(own.id);
      }
    : undefined;
  const versions = versionsReleased ? editor.onVersions : undefined;
  const edit: SpaceLayoutState["edit"] = {
    afterToolbar: versions ? (
      <>
        <div className={css.layoutActions}>
          {reset && (
            <Button
              variant="ghost"
              size="page-action"
              leadingIcon={RotateCcw}
              onClick={reset}
            >
              {t("web.spaces.layoutEditor.resetToTemplate")}
            </Button>
          )}
          <Button
            variant="ghost"
            size="page-action"
            trailingIcon={ChevronRight}
            onClick={versions}
          >
            {t("web.spaces.layoutEditor.versions")}
          </Button>
        </div>
        {editor.afterToolbar}
      </>
    ) : (
      editor.afterToolbar
    ),
    items: draft,
    onItemsChange: setDraft,
    saving: editor.saving,
    saveDisabled: editor.saveDisabled,
    onCancel: editor.cancel,
    onSave: () => {
      editor.save(draft, template, replaced);
    },
    conflict: editor.conflict
      ? {
          title: editor.conflict.title,
          onDismiss: editor.conflict.dismiss,
          onUseLatest: editor.conflict.latest,
          onSaveMine: () =>
            editor.conflict?.overwrite(draft, template, replaced),
        }
      : undefined,
  };
  return {
    items: layout.items,
    edit,
    onEdit: layout.onEdit,
    template,
    removed: Object.values(removed),
    applyTemplate,
    resetTemplate: reset,
    toggleWidget,
  };
}
