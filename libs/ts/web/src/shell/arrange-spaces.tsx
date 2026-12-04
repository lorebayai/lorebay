"use client";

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

const zones = [
  { id: "pinned", label: "Pinned", emptyLabel: "No pinned spaces" },
  { id: "spaces", label: "Your spaces", emptyLabel: "No other spaces" },
];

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
  const [draft, setDraft] = useState(() => pinnedFirst(spaces));
  const save = (
    <Button
      size="page-action"
      variant="primary"
      onClick={() => {
        onSave(draft.map(({ id, pinned }) => ({ id, pinned })));
      }}
    >
      Save
    </Button>
  );
  const cancel = (
    <Button size="page-action" onClick={onCancel}>
      Cancel
    </Button>
  );

  return (
    <ActionDialog
      title="Arrange spaces"
      backLabel="Back to spaces"
      description="Keep your most used spaces first, on every device."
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
      <p className={css.help}>Drag a grip, or use Space and the arrow keys.</p>
      <SortableList
        label="Your space order"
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
