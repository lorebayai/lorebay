import { englishTranslator } from "../story-data/translator";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { GripVertical } from "lucide-react";
import { useState } from "react";
import {
  useColumnWidgetReorder,
  WidgetGridControls,
  widgetGridLabels,
  type WidgetGridItem,
} from "../../patterns/widget-grid";
import { Button } from "../../primitives/button";
import { IconButton } from "../../primitives/icon-button";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { world } from "../story-data/world";
import css from "./widget-grid-columns.stories.module.css";

type Item = WidgetGridItem & { kind: string };
const layout: readonly Item[] = [
  { id: "goals", key: "goals", kind: "My goals", size: "M" },
  { id: "results", key: "results", kind: "Latest results", size: "S" },
  { id: "agents", key: "agents", kind: "My agents", size: "M" },
  { id: "week", key: "week", kind: "This week", size: "L" },
];
const sizes = ["S", "M", "L"] as const;
const labels = widgetGridLabels(englishTranslator, "home");
const columns = (items: readonly Item[]) => [
  items.filter((_, index) => index % 2 === 0),
  items.filter((_, index) => index % 2 === 1),
];

function ColumnEditor({ narrow = false }: { narrow?: boolean }) {
  const entries = world.spaces.map(({ id, name }) => ({
    id,
    label: narrow ? `${name} · ${world.worstCase.org.name}` : name,
  }));
  const [items, update] = useState<readonly Item[]>(() =>
    narrow
      ? layout.map((item) => ({ ...item, scope: ["crew", "ops"] }))
      : layout,
  );
  const [status, say] = useState("");
  const {
    root,
    line,
    lift,
    startPointer,
    movePointer,
    endPointer,
    keyboard,
    cancelKeyboard,
    recoverFocus,
  } = useColumnWidgetReorder({
    items,
    update,
    title: (kind) => kind,
    say,
    projectColumns: columns,
  });
  function change(id: string, patch: Partial<Item>) {
    update((previous) =>
      previous.map((entry) =>
        entry.id === id ? { ...entry, ...patch } : entry,
      ),
    );
  }

  return (
    <section className={css.editor} data-narrow={narrow || undefined}>
      <div
        ref={root}
        className={css.columns}
        onPointerMove={movePointer}
        onPointerUp={(event) => {
          endPointer(event, true);
        }}
        onPointerCancel={(event) => {
          endPointer(event, false);
        }}
        onLostPointerCapture={(event) => {
          endPointer(event, false);
        }}
      >
        {columns(items).map((column, index) => (
          <div key={index} data-column-lane={index} className={css.lane}>
            {column.map((item) => (
              <div key={item.id} data-column-item={item.id}>
                <div className={css.card} data-column-surface="">
                  <strong>{item.kind}</strong>
                  <div className={css.controls}>
                    <IconButton
                      icon={GripVertical}
                      label={labels.move(item.kind)}
                      className={css.grip}
                      data-column-grip=""
                      aria-pressed={lift?.id === item.id}
                      onPointerDown={(event) => {
                        startPointer(event, item);
                      }}
                      onKeyDown={(event) => {
                        keyboard(event, item);
                      }}
                      onBlur={() => {
                        cancelKeyboard(item.id);
                      }}
                    />
                    <WidgetGridControls
                      variant="columns"
                      item={item}
                      title={item.kind}
                      labels={labels}
                      allowedSizes={sizes}
                      spaces={entries}
                      disabled={lift?.id === item.id}
                      onResize={(size) => {
                        change(item.id, { size });
                      }}
                      onScope={(scope) => {
                        change(item.id, { scope });
                      }}
                      onRemove={() => {
                        recoverFocus(
                          items.find((entry) => entry.id !== item.id)?.id ?? "",
                        );
                        update((previous) =>
                          previous.filter(({ id }) => id !== item.id),
                        );
                      }}
                    />
                  </div>
                </div>
              </div>
            ))}
          </div>
        ))}
        <span
          ref={line}
          className={css.marker}
          aria-hidden="true"
          hidden={!lift}
        />
      </div>
      <Button
        data-widget-save=""
        onClick={() => {
          update(layout);
        }}
      >
        Reset layout
      </Button>
      <VisuallyHidden role="status">{status}</VisuallyHidden>
    </section>
  );
}

const meta = {
  title: "Patterns/Widgets/WidgetGrid columns",
  component: ColumnEditor,
  parameters: { layout: "padded" },
} satisfies Meta<typeof ColumnEditor>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Columns: Story = {};
export const NarrowAndLong: Story = { args: { narrow: true } };
