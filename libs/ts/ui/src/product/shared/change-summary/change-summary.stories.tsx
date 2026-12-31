import { Goal } from "lucide-react";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, within } from "storybook/test";
import { Avatar, AvatarFallback } from "../../../primitives/avatar";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectList,
  SelectTrigger,
  SelectValue,
} from "../../../primitives/select";
import { ConfirmDialog } from "../../../patterns/confirm-dialog";
import { world } from "../../story-data/world";
import { fixture, phoneViewport } from "../shared-parts.story-harness";
import { personInitials } from "../person-initials";
import { ChangeSummary, type ChangeSummaryProps } from "./change-summary";

const meta = {
  title: "Product/Shared/ChangeSummary",
  component: ChangeSummary,
  render: (args) => (
    <ConfirmDialog
      defaultOpen
      tone="danger"
      title="Remove a member?"
      description="Their access ends now."
      confirmLabel="Remove"
      cancelLabel="Cancel"
      changes={<ChangeSummary {...args} />}
    />
  ),
} satisfies Meta<typeof ChangeSummary>;
export default meta;
type Story = StoryObj<typeof meta>;

const agents = world.agents
  .filter(({ id }) => id !== "lark")
  .map(({ id, name, harness }) => ({
    id,
    name,
    harness,
  }));

const firstAgent = fixture(agents[0]);
const firstGoal = fixture(world.goals[0]);
const firstPerson = fixture(world.people[0]);

const full: ChangeSummaryProps = {
  passesOn: {
    recipients: world.people.slice(0, 4).map((person) => ({
      person,
      items: world.spaces.flatMap(({ id, name }) => [
        {
          id,
          spaceId: id,
          label: name,
          kind: "space",
          isPrivate: id === "research",
          gainsAccess: id === "research",
        },
        {
          id: `${id}-goal`,
          label: firstGoal.name,
          kind: "goal",
          spaceId: id,
          spaceName: name,
        },
      ]),
    })),
  },
  stops: {
    agents: [
      ...agents,
      ...agents.map((agent) => ({
        ...agent,
        id: `${agent.id}-review`,
        name: `${agent.name} Review`,
      })),
      {
        ...firstAgent,
        id: "cover",
        name: `${firstAgent.name} Cover`,
      },
    ],
    counts: ["30 tasks canceled", "4 requests withdrawn"],
  },
  stays: "Their work, marked as a former member’s.",
};

export const Closed: Story = { args: full };

const openChanges: NonNullable<Story["play"]> = async ({
  canvasElement,
  userEvent,
}) => {
  const page = within(canvasElement.ownerDocument.body);
  await userEvent.click(
    await page.findByRole("button", { name: "See what changes" }),
  );
};

export const Small: Story = {
  args: {
    stops: { agents: agents.slice(0, 1), agentWork: ["2 tasks canceled"] },
    stays: full.stays,
  },
  play: openChanges,
};

export const Large: Story = {
  args: full,
  tags: ["rtl"],
  play: async (context) => {
    await openChanges(context);
    const page = within(context.canvasElement.ownerDocument.body);
    const more = fixture(page.getAllByRole("button", { name: "3 more" })[0]);
    await context.userEvent.click(more);
    const revealed = context.canvasElement.ownerDocument.activeElement;
    await expect(revealed).toHaveTextContent(firstGoal.name);
    await expect(page.getByRole("button", { name: "Cancel" })).toBeVisible();
    await expect(page.getByRole("button", { name: "Remove" })).toBeVisible();
  },
};

export const LargePhone: Story = {
  args: full,
  globals: phoneViewport,
  play: openChanges,
};

export const Handoff: Story = {
  args: {
    passesOn: {
      handoffs: world.goals.slice(0, 2).map(({ id, name }) => ({
        id,
        icon: Goal,
        label: <bdi>{name}</bdi>,
        control: (
          <Select
            items={world.people.map(({ id, name }) => ({
              value: id,
              label: name,
            }))}
            defaultValue={firstPerson.id}
          >
            <SelectTrigger aria-label={`New owner of ${name}`}>
              <SelectValue>
                {({ value }) => {
                  const owner = world.people.find(
                    (person) => person.id === value,
                  );
                  return (
                    owner && (
                      <>
                        <Avatar size="xs" aria-hidden="true">
                          <AvatarFallback>
                            {personInitials(owner.name)}
                          </AvatarFallback>
                        </Avatar>{" "}
                        <bdi>{owner.name}</bdi>
                      </>
                    )
                  );
                }}
              </SelectValue>
            </SelectTrigger>
            <SelectContent>
              <SelectList aria-label={`New owner of ${name}`}>
                {world.people.map((person) => (
                  <SelectItem
                    key={person.id}
                    value={person.id}
                    label={person.name}
                  />
                ))}
              </SelectList>
            </SelectContent>
          </Select>
        ),
      })),
    },
    stops: { agents: agents.slice(0, 1), agentWork: ["2 tasks canceled"] },
    stays: full.stays,
  },
  play: openChanges,
};
