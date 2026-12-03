import type { Meta, StoryObj } from "@storybook/react-vite";
import { Users } from "lucide-react";
import { Card } from "../../primitives/card";
import {
  ApprovalSelect,
  longSpace,
  openApprovalSelect,
  phoneGlobals,
} from "../../primitives/select/select.examples";
import { Tray, TrayHeader } from "../../primitives/tray";
import { PhoneStoryShell } from "../story-data/phone-story-shell";
import { space, world } from "../story-data/world";
import styles from "./interactive-phone-stories.module.css";

const meta = {
  title: "Product/Compositions/Select",
  parameters: { layout: "fullscreen" },
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

function SpaceSettings({ worst = false }: { worst?: boolean }) {
  const ops = space("research")?.name ?? "Customer research";
  return (
    <div className={styles.frame} data-context="select">
      <PhoneStoryShell
        tab="Spaces"
        push={{ back: ops, title: "Space settings" }}
      >
        <Tray>
          <TrayHeader icon={Users} heading={<h2>Joining</h2>} />
          <Card size="tight">
            <ApprovalSelect
              space={worst ? longSpace : ops}
              organization={world.org.name}
              worst={worst}
              phone
            />
          </Card>
        </Tray>
      </PhoneStoryShell>
    </div>
  );
}

export const OnPhone: Story = {
  globals: phoneGlobals,
  play: openApprovalSelect,
  render: () => <SpaceSettings />,
};
export const OnPhoneWorst: Story = {
  globals: phoneGlobals,
  play: openApprovalSelect,
  render: () => <SpaceSettings worst />,
};
export const PhoneClosed: Story = {
  globals: phoneGlobals,
  render: () => <SpaceSettings />,
};
