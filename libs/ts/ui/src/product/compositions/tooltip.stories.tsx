import { scenarioPeople } from "../story-data/scenario-cast";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { TooltipExample } from "../../primitives/tooltip/tooltip.examples";
import { member, space, world } from "../story-data/world";

const meta = {
  title: "Product/Compositions/Tooltip",
  component: TooltipExample,
} satisfies Meta<typeof TooltipExample>;
export default meta;
type Story = StoryObj<typeof meta>;

export const FinanceGoal: Story = {
  args: {
    defaultTip: "search",
    showLongName: true,
    space: space("ops")?.name,
    goal: world.goals.find(({ key }) => key === "G-6")?.name,
    member: member("dana"),
    longMember: { name: scenarioPeople.maximiliana.name, role: "Member" },
  },
};
