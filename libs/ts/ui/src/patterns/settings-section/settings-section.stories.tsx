import type { Meta, StoryObj } from "@storybook/react-vite";
import { Button } from "../../primitives/button";
import { DescriptionList } from "../description-list";
import { SettingsSection } from "./settings-section";

const meta = {
  title: "Patterns/SettingsSection",
  component: SettingsSection,
  tags: ["autodocs"],
  args: {
    title: "Profile",
    description: "Your account details in Lorebay.",
    children: (
      <DescriptionList
        items={[
          { term: "Name", description: "Elena Ortiz" },
          { term: "Email", description: "elena@rowanfield.example" },
        ]}
      />
    ),
  },
} satisfies Meta<typeof SettingsSection>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {};

export const WithActions: Story = {
  args: {
    title: "Email",
    description: "Use this address to sign in and receive account updates.",
    actions: <Button variant="secondary">Change email</Button>,
    children: (
      <DescriptionList
        items={[{ term: "Email", description: "elena@rowanfield.example" }]}
      />
    ),
  },
};

export const LongContent: Story = {
  args: {
    title: "Email address for your account at Rowanfield",
    description:
      "We send sign-in links, account updates and the activity emails you choose to this address.",
    actions: <Button variant="secondary">Change email</Button>,
    children: (
      <DescriptionList
        items={[
          {
            term: "Email",
            description:
              "elena.ortiz+knowledge-operations-release-coordination@rowanfield.example",
          },
        ]}
      />
    ),
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};
