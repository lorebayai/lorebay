import type { Meta, StoryObj } from "@storybook/react-vite";
import { DescriptionList } from "./description-list";

const meta = {
  title: "Patterns/DescriptionList",
  component: DescriptionList,
  tags: ["autodocs"],
} satisfies Meta<typeof DescriptionList>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Profile: Story = {
  args: {
    items: [
      { term: "Name", description: "Elena Ortiz" },
      { term: "Email", description: "elena@rowanfield.example" },
      {
        term: "Member since",
        description: <time dateTime="2026-03-03">March 3, 2026</time>,
      },
    ],
  },
};

export const Membership: Story = {
  args: {
    items: [
      { term: "Role", description: "Admin" },
      { term: "Digest", description: "Weekly" },
      {
        term: "Joined on",
        description: <time dateTime="2027-03-03">March 3, 2027</time>,
      },
      { term: "Spaces", description: 12 },
    ],
  },
};

export const LongContent: Story = {
  args: {
    items: [
      {
        term: "Email",
        description:
          "elena.ortiz+knowledge-operations-release-coordination@rowanfield.example",
      },
      {
        term: "Organization",
        description: "Rowanfield Customer Research and Knowledge Operations",
      },
    ],
  },
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { viewport: { defaultViewport: "phone" } },
};
