"use client";

import { useTranslations } from "#translator";
import { Notice } from "@lorebay/ui/notice";
import type { PageWidget } from "@lorebay/ui/widget-grid";
import { useRef, useState, type ReactNode } from "react";

import type { SpaceLayoutAnswer } from "../../api/layouts";
import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import type { WebMessageKey } from "../../../messages";
import { saveLayoutFailed } from "../../views/spaces/spaces/space-overview/model";
import type { SpaceLayout } from "../../views/spaces/spaces/space-layout-editor";
import { saveLayoutAction } from "../actions/space-layout";
import { networkResult } from "./network-result";
import {
  mergeLayout,
  overviewCatalog,
  overviewTemplates,
  pageWidgets,
} from "./overview-layout";

type LayoutError = {
  messageKey?: WebMessageKey;
  detail?: string;
};

type Editing = {
  /** A new one starts the editor's draft over from `base`. */
  session: number;
  /** What the lead opened, or took with See theirs; a save is checked against its revision. */
  base: SpaceLayoutAnswer;
  conflict?: { title: string; revision: number; theirs: SpaceLayoutAnswer };
  error?: LayoutError;
  locked?: boolean;
  saving?: boolean;
};

// Refusals that no later Save can pass while this editor is open.
const lasting = [
  "access.role_not_allowed",
  "space.archived",
  "space.held",
] as const;

const newest = (next: SpaceLayoutAnswer) => (old: SpaceLayoutAnswer) =>
  next.revision >= old.revision ? next : old;

const reveal = (node: HTMLElement | null) => {
  node?.scrollIntoView({ block: "nearest" });
};

/** The Overview's layout: the newest saved one, and a lead's draft until it is saved. */
export function useLayoutEditor({
  layout,
  namespace,
  space,
  released,
  onEdit,
  readOnly,
}: {
  layout: SpaceLayoutAnswer;
  /** The namespace's and space's IDs. */
  namespace: string;
  space: string;
  released: ReadonlySet<string>;
  onEdit: () => void;
  readOnly?: boolean;
}) {
  const t = useTranslations();
  const [saved, setSaved] = useState(layout);
  const [served, setServed] = useState(layout);
  if (served !== layout) {
    setServed(layout);
    setSaved(newest(layout));
  }
  const [editing, setEditing] = useState<Editing>();
  const [draftKinds, setDraftKinds] = useState<readonly string[]>([]);
  const [galleryOpen, setGalleryOpen] = useState(false);
  const [templatesOpen, setTemplatesOpen] = useState(false);
  // A Save nobody answered goes again under the same key, so it can't apply twice.
  const attempt = useRef<{ payload: string; key: string }>(null);
  // A ref, so that a second press in the same frame already meets a running save.
  const inFlight = useRef(false);

  const change = (next: Partial<Editing>) => {
    setEditing((current) => current && { ...current, ...next });
  };

  async function submit(
    draft: readonly PageWidget[],
    template: string | undefined,
    replaced: boolean,
    conflict?: Editing["conflict"],
  ) {
    if (readOnly || !editing || inFlight.current) return;
    const { base } = editing;
    const picked = replaced
      ? overviewTemplates(released).find(({ id }) => id === template)
      : undefined;
    const over = picked ?? conflict?.theirs ?? base;
    const save = {
      namespace,
      space,
      revision: (conflict ?? base).revision,
      template: picked?.id,
      widgets: mergeLayout(over.widgets, base.widgets, draft, released),
    };
    const payload = JSON.stringify(save);
    const key =
      attempt.current?.payload === payload
        ? attempt.current.key
        : newIdempotencyKey();
    attempt.current = { payload, key };
    inFlight.current = true;
    change({ saving: true, error: undefined });
    let result;
    try {
      result = await networkResult(() =>
        saveLayoutAction({ ...save, idempotencyKey: key }),
      );
    } catch (error) {
      change({
        saving: false,
        conflict: undefined,
        error: {},
      });
      throw error;
    } finally {
      inFlight.current = false;
    }
    if (result.ok || result.code !== "unavailable") attempt.current = null;
    if (result.ok) {
      setSaved(newest(result.value));
      setEditing(undefined);
    } else if ("conflict" in result) {
      change({ saving: false, conflict: result.conflict });
    } else {
      change({
        saving: false,
        conflict: undefined,
        error: { messageKey: result.messageKey, detail: result.detail },
        locked: lasting.some((code) => code === result.code),
      });
    }
  }

  const editor: SpaceLayout["editor"] = editing && {
    template: editing.base.template ?? undefined,
    session: editing.session,
    saving: editing.saving,
    saveDisabled: readOnly || editing.locked,
    cancel: () => {
      if (!inFlight.current) setEditing(undefined);
    },
    onDraftKinds: setDraftKinds,
    save: (draft, template, replaced) => {
      void submit(draft, template, replaced);
    },
    conflict: editing.conflict && {
      title: editing.conflict.title,
      dismiss: () => {
        if (!inFlight.current) change({ conflict: undefined });
      },
      latest: () => {
        const theirs = editing.conflict?.theirs;
        if (!theirs || inFlight.current) return;
        setSaved(newest(theirs));
        setEditing({ session: editing.session + 1, base: theirs });
      },
      overwrite: (draft, template, replaced) => {
        void submit(draft, template, replaced, editing.conflict);
      },
    },
    catalog: {
      ...overviewCatalog(t, released),
      galleryOpen,
      onGallery: setGalleryOpen,
      templatesOpen,
      onTemplates: setTemplatesOpen,
      onAdded: () => {},
    },
  };

  return {
    saved,
    editing: Boolean(editing),
    draftKinds,
    /** `tools` are drawn in the editor, under what a refused save says. */
    layout: (tools: ReactNode): SpaceLayout => ({
      items: pageWidgets((editing?.base ?? saved).widgets, released),
      editor: editor && {
        ...editor,
        afterToolbar: (
          <>
            {editing?.error && (
              <Notice ref={reveal} tone="danger" role="alert">
                {refusalText(t, editing.error) ?? saveLayoutFailed(t)}
              </Notice>
            )}
            {tools}
          </>
        ),
      },
      onEdit: () => {
        onEdit();
        setDraftKinds(
          pageWidgets(saved.widgets, released).map(({ kind }) => kind),
        );
        setGalleryOpen(false);
        setTemplatesOpen(false);
        setEditing({ session: 0, base: saved });
      },
    }),
  };
}
