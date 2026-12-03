import type { Meta, StoryObj } from "@storybook/react-vite";
import { useEffect, useState } from "react";
import { world } from "../../story-data/world";
import { healthOrder, type DirectorySpace } from "./space-directory-model";
import { SpaceLedger } from "./space-ledger";

const names = [world.me.name, ...world.people.map(({ name }) => name)].slice(
  0,
  4,
);
const rows: DirectorySpace[] = world.spaces
  .slice(0, 4)
  .map(({ id, name, icon, people, agents }, index) => ({
    id,
    name,
    href: "#space",
    icon,
    tint: index === 0 ? 1 : index === 1 ? 2 : 3,
    visibility: "Open",
    joined: true,
    people,
    agents,
    faces: names,
    goals:
      index === 0 ? healthOrder : index === 1 ? ["on-track", "on-track"] : [],
    entries: index === 0 ? 37 : index,
    waiting: index === 0 ? 4 : 0,
    changed: index === 1,
  }));

function LedgerFixture({
  loading = false,
  narrowed = false,
  stress = false,
  phone = false,
  enlarged = false,
  goalCounts,
}: {
  loading?: boolean;
  narrowed?: boolean;
  stress?: boolean;
  phone?: boolean;
  enlarged?: boolean;
  goalCounts?: "unrated" | "mixed";
}) {
  const [opened, setOpened] = useState<string>();
  useEffect(() => {
    if (!enlarged) return;
    const root = document.documentElement;
    const prior = root.style.fontSize;
    root.style.fontSize = "200%";
    return () => {
      root.style.fontSize = prior;
    };
  }, [enlarged]);
  const counted =
    goalCounts &&
    rows.find(
      ({ goals }) => goals.length === (goalCounts === "unrated" ? 0 : 2),
    );
  const records = counted
    ? [{ ...counted, goalCount: counted.goals.length + 1 }]
    : stress
      ? rows.map((row, index): DirectorySpace =>
          index === 0
            ? {
                ...row,
                name: "Επιχειρησιακή ενοποίηση Donaudampfschifffahrtsgesellschaft",
                about: "Александра Вишневская-Ковальчик leads the space.",
                waiting: 9999,
                people: 1200,
                goals: Array.from(
                  { length: 48 },
                  (_, index) =>
                    healthOrder[index % healthOrder.length] ?? "on-track",
                ),
              }
            : row,
        )
      : rows;
  return (
    <section style={{ inlineSize: phone ? "min(100%, 320px)" : undefined }}>
      <SpaceLedger
        title="Your spaces"
        portfolio={records}
        spaces={narrowed ? records.slice(0, 1) : records}
        showOverview={!narrowed}
        loading={loading}
        onOpen={(space) => {
          setOpened(space.name);
        }}
      />
      {opened && <p role="status">{opened}</p>}
    </section>
  );
}
const meta = {
  title: "Product/Spaces/Space ledger",
  component: LedgerFixture,
} satisfies Meta<typeof LedgerFixture>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Ledger: Story = {};
export const UnratedGoals: Story = { args: { goalCounts: "unrated" } };
export const MixedRatedAndUnrated: Story = { args: { goalCounts: "mixed" } };
export const Loading: Story = { args: { loading: true } };
export const SearchResults: Story = { args: { narrowed: true } };
export const LongAndNonLatin: Story = { args: { stress: true } };
export const Phone320: Story = {
  args: { phone: true, stress: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const EnlargedText: Story = {
  args: { phone: true, stress: true, enlarged: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
