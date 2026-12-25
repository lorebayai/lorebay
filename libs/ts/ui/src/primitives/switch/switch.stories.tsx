import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  ChevronLeft,
  House,
  Inbox,
  Layers,
  Newspaper,
  UserRound,
} from "lucide-react";
import { Icon } from "../../icon";
import { Badge } from "../badge";
import { Switch, SwitchRow, SwitchThumb } from "./switch";
import { SettingsSwitchExample } from "./switch.examples";
import styles from "./switch-stories.module.css";

const meta = {
  title: "Primitives/Switch",
  component: SwitchRow,
  subcomponents: { Switch, SwitchThumb },
  tags: ["autodocs"],
} satisfies Meta<typeof SwitchRow>;
export default meta;

type Story = StoryObj;

export const SettingsRows: Story = {
  render: () => <SettingsSwitchExample managedBy="Alex Novak" />,
};

const phoneTabs = [
  { label: "Home", icon: House },
  { label: "Inbox", icon: Inbox },
  { label: "Feed", icon: Newspaper },
  { label: "Spaces", icon: Layers },
  { label: "Me", icon: UserRound },
];
const phone = {
  header: (
    <header className={styles.phoneHeader}>
      <span className={styles.back} aria-hidden="true">
        <Icon icon={ChevronLeft} />
        Me
      </span>
      <h1>Settings</h1>
    </header>
  ),
  footer: (
    <div className={styles.phoneTabs} aria-hidden="true">
      {phoneTabs.map(({ label, icon }) => (
        <span key={label} data-current={label === "Me" ? "" : undefined}>
          <Icon icon={icon} />
          {label}
          {label === "Inbox" && <Badge count={3} placement="phone" />}
        </span>
      ))}
    </div>
  ),
};

export const OnPhone: Story = {
  render: () => <SettingsSwitchExample managedBy="Alex Novak" phone={phone} />,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const LongContent: Story = {
  ...OnPhone,
  render: () => (
    <SettingsSwitchExample
      managedBy="Maximiliana Oyelaran-Featherstonehaugh"
      phone={phone}
      longContent
    />
  ),
};

export const NativeStates: Story = {
  render: () => (
    <form className={styles.nativeStates}>
      <label>
        Single-key shortcuts
        <Switch name="shortcuts" defaultChecked>
          <SwitchThumb />
        </Switch>
      </label>
      <label>
        Summary email
        <Switch name="digest">
          <SwitchThumb />
        </Switch>
      </label>
      <label>
        Storage alerts
        <Switch name="usage" defaultChecked disabled>
          <SwitchThumb />
        </Switch>
      </label>
    </form>
  ),
};
