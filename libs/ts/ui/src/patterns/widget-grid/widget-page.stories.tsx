import type { Meta, StoryObj } from "@storybook/react-vite";
import { Target } from "lucide-react";
import { useState } from "react";
import { Button } from "../../primitives/button";
import { PageHeader } from "../page-header";
import { WidgetFrame } from "../widget-frame";
import { WidgetPage, type PageWidget } from "./widget-page";

const meta = { title: "Patterns/Widgets/WidgetPage" } satisfies Meta;
export default meta;
type Story = StoryObj;

const initial: readonly PageWidget[] = [
  { id: "goals", kind: "Goals", size: "M" },
  { id: "waiting", kind: "Waiting on people", size: "S" },
  { id: "work", kind: "At work now", size: "M" },
  { id: "files", kind: "Latest results", size: "S" },
];

function Example({
  scenario,
  phone = false,
}: {
  scenario: "rows" | "columns" | "edit" | "gallery" | "conflict" | "long";
  phone?: boolean;
}) {
  const [saved, setSaved] = useState<readonly PageWidget[]>(() =>
    scenario === "long"
      ? [
          ...initial,
          {
            id: "long",
            kind: "Kundendienstvereinbarungsdokumentationsfreigabe · مراجعة خطط الإطلاق الإقليمية",
            size: "L",
          },
        ]
      : scenario === "columns"
        ? initial.map((item) => ({ ...item, size: "M" }))
        : initial,
  );
  const [draft, setDraft] = useState(saved);
  const [editing, setEditing] = useState(
    ["edit", "gallery", "conflict"].includes(scenario),
  );
  const [gallery, setGallery] = useState(scenario === "gallery");
  const [conflict, setConflict] = useState(scenario === "conflict");
  function save() {
    setSaved(draft);
    setEditing(false);
    setConflict(false);
  }
  return (
    <main
      style={{
        background: "var(--color-surface)",
        color: "var(--color-on-surface)",
      }}
    >
      <WidgetPage
        header={(action) => <PageHeader title="Crew launch" actions={action} />}
        name={(name) => name}
        items={saved}
        phone={phone}
        variant="configurable"
        renderWidget={(item) => (
          <WidgetFrame
            size={phone ? "phone" : item.size}
            headingLevel={2}
            title={item.kind}
            icon={Target}
          >
            <p>Open work in Crew launch.</p>
          </WidgetFrame>
        )}
        onEdit={() => {
          setDraft(saved);
          setEditing(true);
        }}
        edit={
          editing
            ? {
                items: draft,
                onItemsChange: setDraft,
                onCancel: () => {
                  setEditing(false);
                },
                onSave: save,
                gallery: {
                  open: gallery,
                  onOpenChange: setGallery,
                  content: (
                    <Button
                      onClick={() => {
                        if (!draft.some(({ id }) => id === "knowledge"))
                          setDraft([
                            ...draft,
                            {
                              id: "knowledge",
                              kind: "Knowledge health",
                              size: "M",
                            },
                          ]);
                        setGallery(false);
                      }}
                    >
                      Add Knowledge health
                    </Button>
                  ),
                },
                conflict: conflict
                  ? {
                      title: "Priya changed the layout 2 minutes ago",
                      onDismiss: () => {
                        setConflict(false);
                      },
                      onUseLatest: () => {
                        setSaved(initial);
                        setEditing(false);
                        setConflict(false);
                      },
                      onSaveMine: save,
                    }
                  : undefined,
              }
            : undefined
        }
      />
    </main>
  );
}

export const Rows: Story = { render: () => <Example scenario="rows" /> };
export const AlternatingColumns: Story = {
  render: () => <Example scenario="columns" />,
};
export const Edit: Story = { render: () => <Example scenario="edit" /> };
export const Gallery: Story = { render: () => <Example scenario="gallery" /> };
export const Conflict: Story = {
  render: () => <Example scenario="conflict" />,
};
export const Phone: Story = { render: () => <Example scenario="rows" phone /> };
export const EditingPhone: Story = {
  name: "Edit layout on a phone",
  render: () => <Example scenario="edit" phone />,
};
export const LongLabels: Story = {
  render: () => <Example scenario="long" phone />,
};
