import type { Meta, StoryObj } from "@storybook/react-vite";
import { ChevronDown } from "lucide-react";
import { useState } from "react";
import {
  ConsequenceExampleFrame,
  MemberRemovalExample,
} from "../../patterns/consequence-list/consequence-list.examples";
import { Avatar, AvatarFallback } from "../../primitives/avatar";
import { Button } from "../../primitives/button";
import {
  Menu,
  MenuContent,
  MenuGroup,
  MenuGroupLabel,
  MenuItemIndicator,
  MenuRadioGroup,
  MenuRadioItem,
  MenuTrigger,
} from "../../primitives/menu";
import { world } from "../story-data/world";

const recipientIds = ["elena", "alex", "dana", "priya"];
const recipients = recipientIds.flatMap((id) =>
  world.people.filter((person) => person.id === id),
);
const requests = world.waitingOnOthers.filter(
  (request) => request.who === "Miles Carter" && request.space === "research",
);

const ownedGoal = world.goals.find(
  ({ key, space }) => key === "G-3" && space === "research",
);
const departingMember = world.people.find(({ id }) => id === "miles");

function RecipientPicker({
  assignment,
  disabled,
}: {
  assignment: string;
  disabled?: boolean;
}) {
  const [selected, setSelected] = useState(world.me.name);
  const [firstName] = selected.split(" ");
  return (
    <Menu presentation="popover">
      <MenuTrigger
        render={<Button size="sm" trailingIcon={ChevronDown} />}
        disabled={disabled}
        aria-label={`Pass ${assignment} to ${selected}`}
      >
        {firstName}
      </MenuTrigger>
      <MenuContent>
        <MenuGroup>
          <MenuGroupLabel>Pass to</MenuGroupLabel>
          <MenuRadioGroup
            value={selected}
            onValueChange={setSelected}
            aria-label="Pass to"
          >
            {recipients.map((recipient) => (
              <MenuRadioItem
                key={recipient.id}
                value={recipient.name}
                label={recipient.name}
                closeOnSelect
              >
                <Avatar size="xs" aria-hidden="true">
                  <AvatarFallback>{recipient.initial}</AvatarFallback>
                </Avatar>
                <span>{recipient.name}</span>
                <MenuItemIndicator />
              </MenuRadioItem>
            ))}
          </MenuRadioGroup>
        </MenuGroup>
      </MenuContent>
    </Menu>
  );
}

function MemberRemovalWithPickers({ disabled }: { disabled?: boolean }) {
  return (
    <ConsequenceExampleFrame>
      <MemberRemovalExample
        memberName={departingMember?.name.split(" ")[0]}
        goal={ownedGoal && { key: ownedGoal.key, title: ownedGoal.name }}
        goalRecipient={
          <RecipientPicker assignment="the goal" disabled={disabled} />
        }
        requestRecipient={
          <RecipientPicker assignment="the requests" disabled={disabled} />
        }
        requests={requests}
      />
    </ConsequenceExampleFrame>
  );
}

const meta = {
  title: "Product/Compositions/ConsequenceList",
  component: MemberRemovalWithPickers,
  parameters: { layout: "centered" },
} satisfies Meta<typeof MemberRemovalWithPickers>;

export default meta;
type Story = StoryObj<typeof meta>;

export const WithPickers: Story = {};

export const DisabledPickers: Story = { args: { disabled: true } };
