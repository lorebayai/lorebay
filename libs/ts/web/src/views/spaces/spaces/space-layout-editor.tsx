import { ChevronRight, RotateCcw } from "lucide-react";
import { Button } from "@lorebay/ui/button";
import { useState, type ReactNode } from "react";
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
    cancel: () => void;
    save: (items: readonly PageWidget[], template?: string) => void;
    conflict?: {
      title: string;
      dismiss: () => void;
      latest: () => void;
      overwrite: (items: readonly PageWidget[], template?: string) => void;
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
export function useSpaceLayout(
  layout: SpaceLayout,
  preview: (kind: string) => ReactNode,
  versionsReleased: boolean,
): Pick<WidgetPageProps, "items" | "onEdit" | "edit"> {
  const editor = layout.editor;
  const [editing, setEditing] = useState(Boolean(editor));
  const [draft, setDraft] = useState(layout.items);
  const [template, setTemplate] = useState(editor?.template);
  if (editing !== Boolean(editor)) {
    setEditing(Boolean(editor));
    setDraft(layout.items);
    setTemplate(editor?.template);
  }
  if (!editor) return { items: layout.items, onEdit: layout.onEdit };
  const catalog = editor.catalog;
  function applyTemplate(id: string) {
    const next = catalog?.templates.find((t) => t.id === id);
    if (next) {
      setTemplate(next.id);
      setDraft(next.items);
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
  const reset =
    catalog && catalog.templates.length && template
      ? () => {
          applyTemplate(template);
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
              Reset to template
            </Button>
          )}
          <Button
            variant="ghost"
            size="page-action"
            trailingIcon={ChevronRight}
            onClick={versions}
          >
            Versions
          </Button>
        </div>
        {editor.afterToolbar}
      </>
    ) : (
      editor.afterToolbar
    ),
    items: draft,
    onItemsChange: setDraft,
    onCancel: editor.cancel,
    onSave: () => {
      editor.save(draft, template);
    },
    onReset: versions ? undefined : reset,
    gallery: chooser(false),
    templates: catalog && catalog.templates.length ? chooser(true) : undefined,
    conflict: editor.conflict
      ? {
          title: editor.conflict.title,
          onDismiss: editor.conflict.dismiss,
          onUseLatest: editor.conflict.latest,
          onSaveMine: () => editor.conflict?.overwrite(draft, template),
        }
      : undefined,
  };
  return { items: layout.items, edit, onEdit: layout.onEdit };
}
