import { useTranslations } from "#translator";
import { ChevronRight, RotateCcw } from "lucide-react";
import { Button } from "@lorebay/ui/button";
import { useEffect, useState, type ReactNode } from "react";
import {
  WidgetGallery,
  type WidgetGalleryGroup,
} from "@lorebay/ui/widget-gallery";
import type {
  PageWidget,
  WidgetPageEdit,
  WidgetPageProps,
} from "@lorebay/ui/widget-grid";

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
      context?: "home" | "overview" | "files";
      limit?: number;
      limitReason?: string;
      groups: readonly (Omit<WidgetGalleryGroup, "widgets"> & {
        widgets: readonly Omit<
          WidgetGalleryGroup["widgets"][number],
          "renderPreview"
        >[];
      })[];
      templates: readonly {
        id: string;
        name: string;
        description: string;
        items: readonly PageWidget[];
      }[];
      widgetOrder: readonly string[];
      galleryOpen: boolean;
      onGallery: (open: boolean) => void;
      templatesOpen: boolean;
      onTemplates: (open: boolean) => void;
      onAdded: (kind: string) => void;
    };
  };
};
export type SpaceLayoutState = Pick<
  WidgetPageProps,
  "items" | "onEdit" | "edit"
> & {
  template?: string;
  applyTemplate?: (id: string) => void;
  resetTemplate?: () => void;
  toggleWidget?: (id: string, on: boolean) => void;
};

export function useSpaceLayout(
  layout: SpaceLayout,
  preview: (kind: string) => ReactNode,
  versionsReleased: boolean,
): SpaceLayoutState {
  const t = useTranslations();
  const editor = layout.editor;
  const session = editor ? (editor.session ?? "") : null;
  const [started, setStarted] = useState(session);
  const [draft, setDraft] = useState(layout.items);
  const [template, setTemplate] = useState(editor?.template);
  const [replaced, setReplaced] = useState(false);
  const [removed, setRemoved] = useState<
    Readonly<Record<string, { item: PageWidget; index: number }>>
  >({});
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
  function toggleWidget(id: string, on: boolean) {
    if (on) {
      const kind = id.replace(/^off:/u, "");
      const remembered = removed[kind];
      if (remembered) {
        setDraft((rows) => {
          if (rows.some((row) => row.id === remembered.item.id)) return rows;
          const next = [...rows];
          const at = Math.min(Math.max(0, remembered.index), next.length);
          next.splice(at, 0, remembered.item);
          return next;
        });
        setRemoved((current) =>
          Object.fromEntries(
            Object.entries(current).filter(([key]) => key !== kind),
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
          [found.kind]: { item: found, index },
        }));
      }
      setDraft((rows) => rows.filter((item) => item.id !== id));
    }
  }
  function chooser(templates: boolean) {
    if (!catalog || (templates && !catalog.templates.length)) return;
    const onOpenChange = templates ? catalog.onTemplates : catalog.onGallery;
    const full =
      catalog.limit !== undefined && draft.length >= catalog.limit
        ? catalog.limitReason
        : undefined;
    return {
      open: templates ? catalog.templatesOpen : catalog.galleryOpen,
      onOpenChange,
      content: (
        <WidgetGallery
          context={catalog.context ?? "overview"}
          presentation={templates ? "template-picker" : "widget-picker"}
          full={full}
          templates={catalog.templates.map((t) => ({
            ...t,
            items: t.items.map((item) => ({ id: item.kind, size: item.size })),
          }))}
          groups={catalog.groups
            .map((group) => ({
              ...group,
              widgets: group.widgets
                .filter((item) => !draft.some((w) => w.kind === item.id))
                .map((item) => ({
                  ...item,
                  renderPreview: () => preview(item.id),
                })),
            }))
            .filter((group) => group.widgets.length)
            .sort(
              (left, right) =>
                catalog.widgetOrder.indexOf(left.widgets[0]?.id ?? "") -
                catalog.widgetOrder.indexOf(right.widgets[0]?.id ?? ""),
            )}
          board={{
            value: {
              items: draft.map((item) => ({
                key: item.id,
                id: item.kind,
                size: item.size,
              })),
              templateId: template,
            },
            addedKeys: draft
              .filter(
                (item) => !layout.items.some((saved) => saved.id === item.id),
              )
              .map((item) => item.id),
            add: (item) => {
              if (catalog.limit !== undefined && draft.length >= catalog.limit)
                return undefined;
              const id = item.id + "-" + crypto.randomUUID();
              setDraft((rows) => [
                ...rows,
                { id, kind: item.id, size: item.size },
              ]);
              catalog.onAdded(item.id);
              return id;
            },
            remove: (id) => {
              setDraft((rows) => rows.filter((item) => item.id !== id));
            },
            applyTemplate,
            close: () => {
              onOpenChange(false);
            },
          }}
        />
      ),
    };
  }
  // A layout saved from a template that isn't offered has nothing to go back to.
  const own = catalog?.templates.find((t) => t.id === template);
  const reset = own
    ? () => {
        applyTemplate(own.id);
      }
    : undefined;
  const versions = versionsReleased ? editor.onVersions : undefined;
  const edit: WidgetPageEdit = {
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
    onReset: versions ? undefined : reset,
    gallery: chooser(false),
    templates: catalog && catalog.templates.length ? chooser(true) : undefined,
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
    applyTemplate,
    resetTemplate: reset,
    toggleWidget,
  };
}
