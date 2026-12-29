import { useTranslations } from "#translator";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import { DiffView } from "@lorebay/ui/diff-view";
import {
  isTextRead,
  readFirstKey,
  showRest,
  TextEnd,
  useShowRestLabel,
  useTextRead,
} from "@lorebay/ui/read-first";
import { useId } from "react";
import { conflictFields } from "./entry-editor";
import type { EntryParts } from "./entry-draft";

export function ProposalConfirmation({
  before,
  after,
  mark,
  author,
  phone,
  close,
  approve,
}: {
  before: EntryParts;
  after: EntryParts;
  mark: string;
  author: string;
  phone: boolean;
  close: () => void;
  approve: () => Promise<void>;
}) {
  const t = useTranslations();
  const key = readFirstKey(useId(), mark);
  const read = useTextRead(key);
  const rest = useShowRestLabel();
  return (
    <ConfirmDialog
      open
      presentation={phone ? "sheet" : "dialog"}
      variant="counted-effects"
      title={t("web.library.confirm.reviewEdits")}
      cancelLabel={t("web.library.confirm.keepEditing")}
      confirmLabel={
        read === false ? rest : t("web.library.confirm.approveEdits")
      }
      confirmDisabled={read === undefined}
      onOpenChange={(open, details) => {
        if (details.reason === "action") details.cancel();
        else if (!open) close();
      }}
      onConfirm={async () => {
        if (isTextRead(key)) return approve();
        showRest(key);
      }}
      sections={[
        {
          heading: t("web.library.confirm.entryDetails"),
          rows: [
            [
              t("web.library.editor.fieldTitle"),
              <bdi key="name">{after.name}</bdi>,
            ],
            [
              t("web.library.editor.fieldFolder"),
              <bdi key="folder">{after.folder}</bdi>,
            ],
            [
              t("web.library.confirm.proposedBy"),
              <bdi key="author">{author}</bdi>,
            ],
          ],
        },
        {
          heading: t("web.library.confirm.editedDifference"),
          contentStyle: "plain",
          content: (
            <>
              <DiffView
                path={after.path}
                title={after.name}
                surface="embedded"
                header="legend"
                context="full"
                changes={[
                  {
                    byline: null,
                    fields: conflictFields(t, before, after),
                    body: { before: before.body, after: after.body },
                  },
                ]}
              />
              <TextEnd textKey={key} />
            </>
          ),
        },
      ]}
    />
  );
}
