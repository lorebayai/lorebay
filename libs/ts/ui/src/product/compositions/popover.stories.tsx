import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  ChevronLeft,
  House,
  Inbox,
  Layers,
  Newspaper,
  User,
} from "lucide-react";
import { AppShell } from "../../blocks/shell/app-shell";
import { Button } from "../../primitives/button";
import { SharePopoverExample } from "../../primitives/popover/popover.examples";
import { GoalStatusProgress } from "../goals/goal-status";
import { StatusLabel } from "../shared/status-label";
import { goalChecks, space, world } from "../story-data/world";
import appShellStage from "../../blocks/shell/app-shell/app-shell-stories.module.css";
import { cx } from "../../styles/cx";
import styles from "./interactive-phone-stories.module.css";

const phoneTabs = [
  { id: "home", label: "Home", icon: House },
  { id: "inbox", label: "Inbox", icon: Inbox, count: 3 },
  { id: "feed", label: "Feed", icon: Newspaper },
  { id: "spaces", label: "Spaces", icon: Layers, current: true },
  { id: "me", label: "Me", icon: User },
];

const goal = world.goals.find(({ name }) => name === "Vendor payments");
const meta = {
  title: "Product/Compositions/Popover",
  component: SharePopoverExample,
  parameters: { layout: "fullscreen" },
  args: {
    goal: goal?.name,
    space: goal && space(goal.space)?.name,
    url:
      goal &&
      `https://lorebay.example.com/${world.org.slug}/${goal.space}/goals/${goal.key}`,
    owner: goal?.owner,
    due: goal?.due,
    status: <StatusLabel object="goal" state={goal?.state ?? "risk"} />,
    progress: goal && <GoalStatusProgress checks={goalChecks(goal)} />,
    defaultOpen: true,
  },
} satisfies Meta<typeof SharePopoverExample>;
export default meta;
type Story = StoryObj<typeof meta>;

export const AnchoredShareLink: Story = {
  args: { presentation: "popover" },
};

export const ShareLinkOnPhone: Story = {
  args: { presentation: "sheet", phone: true },
  render: (args) => (
    <SharePopoverExample
      {...args}
      renderFrame={(body) => (
        <AppShell
          className={cx(appShellStage.stage, styles.frame)}
          areas={[]}
          phoneTabs={phoneTabs}
          breadcrumb={null}
          phoneIdentity={() => null}
          search={() => null}
          back={
            <span inert>
              <Button
                variant="ghost"
                leadingIcon={ChevronLeft}
                className={styles.shareBack}
              >
                Goals
              </Button>
            </span>
          }
        >
          {body}
        </AppShell>
      )}
    />
  ),
  globals: { viewport: { value: "phone", isRotated: false } },
};
