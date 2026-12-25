import type { Meta, StoryObj } from "@storybook/react-vite";
import { Bot, Ellipsis, Inbox, Target, Users } from "lucide-react";
import { Seal } from "../../brand/seal";
import { Button } from "../button";
import { Card } from "../card";
import { IconButton } from "../icon-button";
import { VisuallyHidden } from "../visually-hidden";
import { SettingsTray, Tray, TrayHeader } from ".";
import styles from "./tray-stories.module.css";

const meta = {
  title: "Primitives/Tray",
  component: Tray,
  tags: ["autodocs"],
} satisfies Meta<typeof Tray>;

export default meta;
type Story = StoryObj<typeof meta>;

export const WithActions: Story = {
  render: () => (
    <Tray aria-labelledby="waiting-on-you" className={styles.tray}>
      <TrayHeader
        icon={Inbox}
        heading={<h2 id="waiting-on-you">Waiting on you</h2>}
        actions={<IconButton icon={Ellipsis} label="More" size="sm" />}
      />
      <Card>
        <p className={styles.lead}>
          3 wait on you. <span>Two are approvals.</span>
        </p>
        <ul className={styles.rows}>
          <li>Pay Tidewater Print for October?</li>
          <li>Refund order #4821 in full?</li>
          <li>Merge the two discount rules into one</li>
        </ul>
      </Card>
    </Tray>
  ),
};

export const WithoutActions: Story = {
  render: () => (
    <Tray aria-labelledby="waiting-on-people" className={styles.tray}>
      <TrayHeader
        icon={Users}
        heading={<h2 id="waiting-on-people">Waiting on people</h2>}
      />
      <Card className={styles.empty}>
        <div>
          <p className={styles.title}>Nothing waits on others</p>
          <p className={styles.description}>
            When you ask a teammate, you can follow it here.
          </p>
          <Button className={styles.ask}>Ask someone</Button>
        </div>
        <Seal pose="empty" className={styles.seal} />
      </Card>
    </Tray>
  ),
};

export const Tight: Story = {
  render: () => (
    <Tray aria-labelledby="agents" className={styles.tray}>
      <TrayHeader icon={Bot} heading={<h2 id="agents">Agents</h2>} />
      <Card size="tight">
        <ul className={styles.rows}>
          <li>Tide</li>
          <li>Harbor</li>
          <li>Scout</li>
          <li>Quill</li>
        </ul>
      </Card>
    </Tray>
  ),
};

export const OnAPhone: Story = {
  globals: { viewport: { value: "phone" } },
  render: () => (
    <Tray aria-labelledby="my-goals" className={styles.phone}>
      <TrayHeader
        icon={Target}
        heading={
          <h2 id="my-goals" className={styles.phoneHeading}>
            My goals
          </h2>
        }
      />
      <Card>
        <ul className={styles.rows}>
          <li>Crew launch</li>
          <li>Vendor payments</li>
          <li>Crew pricing page</li>
        </ul>
      </Card>
    </Tray>
  ),
};

export const LongHeading: Story = {
  globals: { viewport: { value: "phone" } },
  render: () => (
    <Tray aria-labelledby="supplier-approvals" className={styles.phone}>
      <TrayHeader
        heading={
          <h2 id="supplier-approvals">
            Supplier approvals and payment reconciliation for Müller GmbH
          </h2>
        }
        actions={<IconButton icon={Ellipsis} label="More" size="sm" />}
      />
      <Card size="tight">
        <p>Pay Northwind Freight for November?</p>
      </Card>
    </Tray>
  ),
};

export const Settings: Story = {
  render: () => (
    <main className={styles.tray} aria-labelledby="notification-settings">
      <VisuallyHidden render={<h1 id="notification-settings" />}>
        Notification settings
      </VisuallyHidden>
      <SettingsTray
        icon={Inbox}
        heading="Email preferences"
        description="Choose which emails you receive."
      >
        <p>Request emails are on when something waits on you.</p>
      </SettingsTray>
    </main>
  ),
};

export const SettingsOnAPhone: Story = {
  globals: { viewport: { value: "phone" } },
  render: () => (
    <main className={styles.phone} aria-labelledby="notification-settings">
      <VisuallyHidden render={<h1 id="notification-settings" />}>
        Notification settings
      </VisuallyHidden>
      <SettingsTray
        icon={Inbox}
        heading="Email preferences"
        description="Choose which emails you receive."
        actions={
          <Button variant="ghost" size="touch">
            Preview email
          </Button>
        }
      >
        <p>Send the summary email to Александра Вишневская-Ковальчик.</p>
      </SettingsTray>
    </main>
  ),
};

export const TightSettings: Story = {
  render: () => (
    <main className={styles.tray}>
      <VisuallyHidden render={<h1 />}>Members</VisuallyHidden>
      <SettingsTray
        heading={
          <>
            Open setup links <span>1</span>
          </>
        }
        cardSize="tight"
      >
        <p>Remy Vale · Expires in 6 days</p>
      </SettingsTray>
    </main>
  ),
};

export const TightSettingsOnAPhone: Story = {
  globals: { viewport: { value: "phone" } },
  render: () => (
    <main className={styles.phone}>
      <VisuallyHidden render={<h1 />}>Members</VisuallyHidden>
      <SettingsTray
        heading={
          <>
            Open setup links for the Northwind Industries Holdings International
            team
          </>
        }
        cardSize="tight"
      >
        <p>Александра Вишневская-Ковальчик · Expires in 6 days</p>
      </SettingsTray>
    </main>
  ),
};
