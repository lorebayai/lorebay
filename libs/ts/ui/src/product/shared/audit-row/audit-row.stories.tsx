import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { world } from "../../story-data/world";
import { AuditActor, AuditRow } from "./index";
import css from "./audit-row-stories.module.css";

const meta = {
  title: "Product/Shared/AuditRow",
  parameters: { layout: "fullscreen" },
} satisfies Meta;
export default meta;
type Story = StoryObj;

function Rows({ narrow, zoom }: { narrow?: boolean; zoom?: boolean }) {
  const [selected, setSelected] = useState("person");
  const person = world.people.find(({ id }) => id === "jordan") ?? world.me;
  const agent = world.agents.find(({ id }) => id === "quill");
  const actors = [
    {
      id: "person",
      actor: {
        name: narrow ? world.worstCase.longNonLatinName : person.name,
        initials: person.initial,
      },
      description: "Changed a role · Alex Novak · Member to Admin",
    },
    {
      id: "agent",
      actor: {
        name: agent?.name ?? "Quill",
        initials: "Q",
        harness: agent?.harness,
        actorNote: " for Priya Nair",
      },
      description: "Joined a space · Crew launch",
    },
    {
      id: "system",
      actor: { name: "Lorebay", initials: "L", system: true },
      description: "Applied a retention change · audit kept 400 days",
    },
  ];
  const record = actors.find(({ id }) => id === selected);
  return (
    <section
      className={css.list}
      aria-label="Audit log"
      data-narrow={narrow || undefined}
      data-zoom={zoom || undefined}
    >
      {actors.map(({ id, actor, description }) => (
        <AuditRow
          key={id}
          actor={actor}
          description={description}
          date="Nov 30, 10:02 AM"
          selected={selected === id}
          onOpen={() => {
            setSelected(id);
          }}
        />
      ))}
      {record && <AuditActor actor={record.actor} />}
    </section>
  );
}

export const Records: Story = { render: () => <Rows /> };
export const Narrow: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <Rows narrow />,
};
export const LargeText: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <Rows narrow zoom />,
};
