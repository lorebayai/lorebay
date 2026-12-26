"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { PinButton } from "@lorebay/ui/pin-button";
import { SortableList } from "@lorebay/ui/sortable-list";
import { useState } from "react";
import { ActionDialog } from "./dialog-parts";
import css from "./arrange-spaces.module.css";

type ArrangedSpace = { id: string; name: string; pinned: boolean };

export type ArrangeSpacesProps = {
  spaces: readonly ArrangedSpace[];
  phone: boolean;
  onSave: (spaces: readonly { id: string; pinned: boolean }[]) => void;
  onCancel: () => void;
};

function pinnedFirst(spaces: readonly ArrangedSpace[]) {
  return [
    ...spaces.filter(({ pinned }) => pinned),
    ...spaces.filter(({ pinned }) => !pinned),
  ];
}

export function ArrangeSpaces({
  spaces,
  phone,
  onSave,
  onCancel,
}: ArrangeSpacesProps) {
  const t = useTranslations();
  const zones = [
    {
      id: "pinned",
      label: t("web.shell.arrangeSpaces.pinned"),
      emptyLabel: t("web.shell.arrangeSpaces.noPinned"),
    },
    {
      id: "spaces",
      label: t("web.shell.frame.yourSpaces"),
      emptyLabel: t("web.shell.arrangeSpaces.noOtherSpaces"),
    },
  ];
  const [draft, setDraft] = useState(() => pinnedFirst(spaces));
  const save = (
    <Button
      size="page-action"
      variant="primary"
      onClick={() => {
        onSave(draft.map(({ id, pinned }) => ({ id, pinned })));
      }}
    >
      {t("web.shell.arrangeSpaces.save")}
    </Button>
  );
  const cancel = (
    <Button size="page-action" onClick={onCancel}>
      {t("web.shell.dialogParts.cancel")}
    </Button>
  );

  return (
    <ActionDialog
      title={t("web.shell.arrangeSpaces.title")}
      backLabel={t("web.shell.arrangeSpaces.backLabel")}
      description={t("web.shell.arrangeSpaces.description")}
      phone={phone}
      onClose={onCancel}
      actions={
        phone ? (
          <>
            {save}
            {cancel}
          </>
        ) : (
          <>
            {cancel}
            {save}
          </>
        )
      }
    >
      <p className={css.help}>{t("web.shell.arrangeSpaces.help")}</p>
      <SortableList
        label={t("web.shell.arrangeSpaces.listLabel")}
        zones={zones}
        items={draft.map((space) => ({
          id: space.id,
          label: space.name,
          zone: space.pinned ? "pinned" : "spaces",
          trailing: (
            <PinButton
              objectName={space.name}
              pinned={space.pinned}
              onPinnedChange={(pinned) => {
                setDraft((current) =>
                  pinnedFirst(
                    current.map((entry) =>
                      entry.id === space.id ? { ...entry, pinned } : entry,
                    ),
                  ),
                );
              }}
            />
          ),
        }))}
        onReorder={(items) => {
          setDraft(
            items.map(({ id, label, zone }) => ({
              id,
              name: label,
              pinned: zone === "pinned",
            })),
          );
        }}
      />
    </ActionDialog>
  );
}
