import type { Meta, StoryObj } from "@storybook/react-vite";
import { Layers, Lock, UserPlus, Users } from "lucide-react";
import { useId, useState } from "react";
import { Avatar, AvatarFallback } from "../../primitives/avatar";
import { Input } from "../../primitives/input";
import { RadioGroup, RadioOption } from "../../primitives/radio-group";
import { RadioExampleFrame } from "../../primitives/radio-group/radio-group.examples";
import styles from "../../primitives/radio-group/radio-group-examples.module.css";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "../../primitives/segmented-control";
import { PhoneStoryShell } from "../story-data/phone-story-shell";
import { world } from "../story-data/world";

const roles = [
  {
    id: "admin",
    label: "Admin",
    description: "Manages people and the org's settings",
  },
  { id: "member", label: "Member", description: "Works in spaces" },
] as const;

const fixtures = {
  demo: { org: world.org.name, person: world.worstCase.short },
  worst: { org: world.worstCase.org.name, person: world.worstCase.long },
};

function RadioGroupComposition({
  context = "role",
  phone = false,
  worst = false,
}: {
  context?: "role" | "visibility";
  phone?: boolean;
  worst?: boolean;
}) {
  const legend = useId();
  const [view, setView] = useState<string | null>(context);
  const [data, setData] = useState<string | null>(worst ? "worst" : "demo");
  const [role, setRole] = useState<string | null>("member");
  const [visibility, setVisibility] = useState<string | null>("open");
  const { org, person } = fixtures[data === "worst" ? "worst" : "demo"];
  const showRoles = view === "role";
  const size = phone ? "phone" : "default";

  return (
    <RadioExampleFrame
      heading={showRoles ? `Add to ${org}` : "New space"}
      icon={showRoles ? UserPlus : Layers}
      phone={phone}
      renderPhone={
        phone
          ? (body) => (
              <PhoneStoryShell
                tab={showRoles ? "Me" : "Spaces"}
                push={
                  showRoles
                    ? { back: "Members", title: "Add people" }
                    : { back: "Spaces", title: "New space" }
                }
              >
                {body}
              </PhoneStoryShell>
            )
          : undefined
      }
      controls={
        <>
          <SegmentedControl
            aria-label="Story data"
            value={data}
            onValueChange={setData}
          >
            <SegmentedControlItem value="demo">Demo</SegmentedControlItem>
            <SegmentedControlItem value="worst">
              Worst case
            </SegmentedControlItem>
          </SegmentedControl>
          {phone && (
            <SegmentedControl
              aria-label="Phone form"
              value={view}
              onValueChange={setView}
            >
              <SegmentedControlItem value="role">Role</SegmentedControlItem>
              <SegmentedControlItem value="visibility">
                New space
              </SegmentedControlItem>
            </SegmentedControl>
          )}
        </>
      }
    >
      {showRoles ? (
        <>
          <p className={styles.invitee}>
            <Avatar size="sm" variant="hollow" aria-hidden="true">
              <AvatarFallback>{person.initial}</AvatarFallback>
            </Avatar>
            <span>{person.name}</span>
          </p>
          <div>
            <span id={legend} className={styles.legend}>
              Role
            </span>
            <RadioGroup
              name="role"
              required
              value={role}
              onValueChange={setRole}
              aria-labelledby={legend}
              size={size}
            >
              {roles.map((item) => (
                <RadioOption
                  key={item.id}
                  value={item.id}
                  label={item.label}
                  description={item.description}
                />
              ))}
            </RadioGroup>
          </div>
        </>
      ) : (
        <>
          <label className={styles.nameField}>
            Name
            <Input name="name" placeholder="Partners" autoComplete="off" />
          </label>
          <div>
            <span id={legend} className={styles.legend}>
              Who can find it
            </span>
            <RadioGroup
              name="visibility"
              required
              value={visibility}
              onValueChange={setVisibility}
              aria-labelledby={legend}
              variant="cards"
              size={size}
            >
              <RadioOption
                value="open"
                label="Open"
                icon={Users}
                description={`Anyone in ${org} can find and join it.`}
              />
              <RadioOption
                value="private"
                label="Private"
                icon={Lock}
                description="Only people you add can see it."
              />
            </RadioGroup>
          </div>
        </>
      )}
    </RadioExampleFrame>
  );
}

const meta = {
  title: "Product/Compositions/RadioGroup",
  component: RadioGroupComposition,
  parameters: { layout: "padded" },
} satisfies Meta<typeof RadioGroupComposition>;

export default meta;
type Story = StoryObj<typeof meta>;

export const AddRoles: Story = {};
export const SpaceVisibility: Story = { args: { context: "visibility" } };
export const AddOnPhone: Story = {
  args: { phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const SpaceOnPhone: Story = {
  args: { context: "visibility", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const WorstCase: Story = {
  args: { phone: true, worst: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
