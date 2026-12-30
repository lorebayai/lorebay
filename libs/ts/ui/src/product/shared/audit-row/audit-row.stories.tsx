import type { Meta, StoryObj } from "@storybook/react-vite";
import { Link } from "../../../primitives/link";
import { world } from "../../story-data/world";
import { AuditRow, AuditRowGroup } from "./index";
import css from "./audit-row-stories.module.css";

const meta = {
  title: "Product/Shared/AuditRow",
  parameters: { layout: "fullscreen" },
} satisfies Meta;
export default meta;
type Story = StoryObj;

function Rows({
  phone,
  narrow,
  zoom,
  openDefault,
}: {
  phone?: boolean;
  narrow?: boolean;
  zoom?: boolean;
  openDefault?: boolean;
}) {
  const jordan = world.people.find(({ id }) => id === "jordan") ?? world.me;
  const priya = world.people.find(({ id }) => id === "priya") ?? world.me;
  const dana = world.people.find(({ id }) => id === "dana") ?? world.me;
  const alex = world.people.find(({ id }) => id === "alex") ?? world.me;
  const quill = world.agents.find(({ id }) => id === "quill");
  const crew = world.spaces.find(({ id }) => id === "crew");
  const task = world.tasks.find(({ key }) => key === "T-41");

  return (
    <section
      className={css.list}
      aria-label="Audit log"
      data-narrow={narrow || undefined}
      data-zoom={zoom || undefined}
    >
      <AuditRowGroup phone={phone} listLabel="Today">
        <AuditRow
          listItem
          phone={phone}
          defaultOpen={openDefault}
          actor={{
            name: narrow ? world.worstCase.longNonLatinName : jordan.name,
            initials: jordan.initial,
          }}
          sentence={
            <>
              <strong>
                <bdi>
                  {narrow ? world.worstCase.longNonLatinName : jordan.name}
                </bdi>
              </strong>{" "}
              changed <bdi>{alex.name}</bdi>’s role
            </>
          }
          time="10:02 AM"
          dateTime="2026-11-30T10:02:00Z"
          details={[
            {
              label: "Target",
              value: (
                <Link variant="prose" href="#alex">
                  <bdi>{alex.name}</bdi>
                </Link>
              ),
            },
            { label: "When", value: "Nov 30, 10:02 AM" },
          ]}
        />
        <AuditRow
          listItem
          phone={phone}
          actor={{
            name: quill?.name ?? "Quill",
            initials: "Q",
            agent: true,
            harness: quill?.harness,
          }}
          sentence={
            <>
              <strong>
                <bdi>{quill?.name ?? "Quill"}</bdi>
              </strong>{" "}
              joined <bdi>{crew?.name ?? "Crew launch"}</bdi>
            </>
          }
          time="9:40 AM"
          dateTime="2026-11-30T09:40:00Z"
          details={[
            { label: "Space", value: crew?.name ?? "Crew launch" },
            { label: "Sponsor", value: priya.name },
            { label: "When", value: "Nov 30, 9:40 AM" },
          ]}
        />
        <AuditRow
          listItem
          phone={phone}
          actor={{
            name: dana.name,
            initials: dana.initial,
            former: true,
          }}
          sentence={
            <>
              <strong>
                <bdi>{dana.name}</bdi>, by token <bdi>weekly-report</bdi>,
              </strong>{" "}
              planned a task
            </>
          }
          time="8:15 AM"
          dateTime="2026-11-30T08:15:00Z"
          details={[
            {
              label: "Target",
              value: (
                <Link variant="prose" href="#task">
                  <bdi>{task?.key ?? "T-41"}</bdi>{" "}
                  <bdi>{task?.title ?? "Refunds batch"}</bdi>
                </Link>
              ),
            },
            { label: "Space", value: crew?.name ?? "Crew launch" },
            { label: "When", value: "Nov 30, 8:15 AM" },
          ]}
        />
        <AuditRow
          listItem
          phone={phone}
          actor={{ name: "Lorebay", initials: "L", system: true }}
          sentence={
            <>
              <strong>Lorebay</strong> removed a file version
            </>
          }
          time="7:30 AM"
          dateTime="2026-11-30T07:30:00Z"
        />
      </AuditRowGroup>
    </section>
  );
}

export const Records: Story = { tags: ["rtl"], render: () => <Rows /> };
export const Expanded: Story = { render: () => <Rows openDefault /> };
export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <Rows phone />,
};
export const Narrow: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <Rows phone narrow />,
};
export const LargeText: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <Rows narrow zoom />,
};
