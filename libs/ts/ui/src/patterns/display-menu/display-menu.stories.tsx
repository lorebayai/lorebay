import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { expect, userEvent, waitFor, within } from "storybook/test";
import { DisplayMenu, type DisplayFact } from "./display-menu";

const meta = {
  title: "Patterns/Display menu",
  component: DisplayMenu,
  parameters: { layout: "centered" },
  args: {
    presentation: "popover",
    changed: false,
    onReset: () => {},
  },
} satisfies Meta<typeof DisplayMenu>;

export default meta;
type Story = StoryObj<typeof meta>;

function InteractiveDisplayMenu({
  presentation = "popover",
  defaultOpen = false,
  initialChanged = false,
  withAllParts = false,
  withAlsoShow = false,
}: {
  presentation?: "popover" | "sheet";
  defaultOpen?: boolean;
  initialChanged?: boolean;
  withAllParts?: boolean;
  withAlsoShow?: boolean;
}) {
  const [open, setOpen] = useState(defaultOpen);
  const [view, setView] = useState("list");
  const [group, setGroup] = useState("status");
  const [sort, setSort] = useState(initialChanged ? "role" : "name");
  const [alsoShow, setAlsoShow] = useState("nothing");
  const [facts, setFacts] = useState<DisplayFact[]>([
    { id: "work", label: "Work", shown: initialChanged },
    { id: "former", label: "Former members", shown: false },
  ]);
  const changed =
    view !== "list" ||
    group !== "status" ||
    sort !== "name" ||
    facts.some((fact) => fact.shown);

  return (
    <div style={{ display: "grid", gap: 12, justifyItems: "end" }}>
      {presentation === "sheet" && !open && (
        <button
          type="button"
          onClick={() => {
            setOpen(true);
          }}
        >
          Open Display
        </button>
      )}
      <DisplayMenu
        presentation={presentation}
        open={presentation === "sheet" ? open : undefined}
        onOpenChange={presentation === "sheet" ? setOpen : undefined}
        defaultOpen={presentation === "popover" ? defaultOpen : undefined}
        views={
          withAllParts
            ? {
                options: [
                  { id: "list", label: "List" },
                  { id: "board", label: "Board" },
                ],
                value: view,
                onChange: setView,
              }
            : undefined
        }
        groups={
          withAllParts
            ? {
                options: [
                  { id: "status", label: "Status" },
                  { id: "goal", label: "Goal" },
                  { id: "none", label: "None" },
                ],
                value: group,
                onChange: setGroup,
              }
            : undefined
        }
        sorts={{
          options: [
            { id: "name", label: "Name" },
            { id: "role", label: "Role" },
          ],
          value: sort,
          onChange: setSort,
        }}
        alsoShow={
          withAlsoShow
            ? {
                options: [
                  { id: "nothing", label: "Nothing" },
                  { id: "goal", label: "Goal" },
                  { id: "agent", label: "Agent’s name" },
                ],
                value: alsoShow,
                onChange: setAlsoShow,
              }
            : undefined
        }
        facts={facts}
        onFactChange={(id, shown) => {
          setFacts((current) =>
            current.map((fact) => (fact.id === id ? { ...fact, shown } : fact)),
          );
        }}
        changed={changed}
        onReset={() => {
          setView("list");
          setGroup("status");
          setSort("name");
          setFacts((current) =>
            current.map((fact) => ({ ...fact, shown: false })),
          );
        }}
      />
    </div>
  );
}

export const Closed: Story = {
  tags: ["rtl"],
  render: () => <InteractiveDisplayMenu />,
};

export const Open: Story = {
  tags: ["rtl"],
  render: () => <InteractiveDisplayMenu defaultOpen />,
  async play({ canvasElement }) {
    const body = within(canvasElement.ownerDocument.body);
    const menu = await body.findByRole("menu", { name: "Display" });
    await waitFor(() => expect(menu).toBeVisible());
    await userEvent.click(body.getByRole("menuitem", { name: /Sort/u }));
    const radio = await body.findByRole("menuitemradio", { name: "Role" });
    await waitFor(() => expect(radio).toBeVisible());
  },
};

export const Changed: Story = {
  render: () => <InteractiveDisplayMenu initialChanged defaultOpen />,
};

export const EveryPart: Story = {
  tags: ["rtl"],
  render: () => <InteractiveDisplayMenu withAllParts defaultOpen />,
};

export const PhoneSheet: Story = {
  name: "Open on phone",
  tags: ["rtl"],
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <InteractiveDisplayMenu presentation="sheet" defaultOpen />,
};

export const PhoneAlsoShow: Story = {
  name: "Phone with Also show",
  tags: ["rtl"],
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <InteractiveDisplayMenu presentation="sheet" withAlsoShow defaultOpen />
  ),
};

function MultiFilterDisplayMenu({
  presentation = "popover",
  markAllDisabled = false,
}: {
  presentation?: "popover" | "sheet";
  markAllDisabled?: boolean;
}) {
  const [kinds, setKinds] = useState<string[]>(["results", "answers"]);
  const [open, setOpen] = useState(true);
  return (
    <DisplayMenu
      presentation={presentation}
      open={presentation === "sheet" ? open : undefined}
      onOpenChange={presentation === "sheet" ? setOpen : undefined}
      defaultOpen={presentation === "popover" ? true : undefined}
      filters={[
        {
          id: "kind",
          label: "Kind",
          multiple: true,
          options: [
            { id: "results", label: "Results" },
            { id: "answers", label: "Requests" },
            { id: "knowledge", label: "Knowledge" },
          ],
          values: kinds,
          onValuesChange: setKinds,
        },
      ]}
      onMarkAllRead={() => {}}
      markAllLabel="Mark all seen"
      markAllDisabled={markAllDisabled}
      changed={kinds.length > 0}
      onReset={() => {
        setKinds([]);
      }}
    />
  );
}

export const MultiSelectAndMarkAll: Story = {
  name: "Multi-select filter and mark all",
  render: () => <MultiFilterDisplayMenu />,
};

export const MarkAllDisabled: Story = {
  name: "Mark all disabled",
  render: () => <MultiFilterDisplayMenu markAllDisabled />,
};

export const PhoneMultiSelectAndMarkAll: Story = {
  name: "Phone multi-select filter and mark all",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <MultiFilterDisplayMenu presentation="sheet" />,
};
