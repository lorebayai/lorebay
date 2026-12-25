import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { useGlobals } from "storybook/preview-api";
import { MenuItem, MenuSeparator } from "../../../primitives/menu";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import {
  UserMenu,
  UserMenuMe,
  type UserMenuAppearance,
  type UserMenuProps,
} from "./user-menu";
import { userMenuLabels, userMenuMeLabels } from "./user-menu.examples";
import styles from "./user-menu-stories.module.css";

const elena = {
  name: "Elena Ortiz",
  email: "elena@rowanfield.example",
  initials: "E",
};

const longIdentity = {
  name: "Maximiliana Oyelaran-Featherstonehaugh",
  email: "elena.ortiz.product-marketing.launch-coordination@rowanfield.example",
  initials: "M",
};

function useStoryAppearance(): UserMenuAppearance {
  const [globals, updateGlobals] = useGlobals();
  const theme: unknown = globals.theme;
  return {
    value: theme === "light" || theme === "dark" ? theme : "system",
    onValueChange: (value) => {
      updateGlobals({ theme: value });
    },
  };
}

function RailExample({
  appearance,
  ...props
}: UserMenuProps & { appearance: UserMenuAppearance }) {
  const [location, setLocation] = useState("Home");
  return (
    <main className={styles.railStage}>
      <VisuallyHidden render={<h1 />}>Account menu</VisuallyHidden>
      <div className={styles.rail}>
        <UserMenu
          {...props}
          placement="rail"
          appearance={appearance}
          actions={{
            profile: {
              onSelect: () => {
                setLocation("Settings › Profile");
              },
            },
            settings: {
              onSelect: () => {
                setLocation("Settings");
              },
            },
            help: {
              onSelect: () => {
                setLocation("Help and shortcuts");
              },
            },
            signOut: {
              onSelect: () => {
                setLocation("Signed out");
              },
            },
            ...props.actions,
          }}
        />
      </div>
      <div className={styles.page} aria-live="polite">
        {location}
      </div>
    </main>
  );
}

function PhoneExample({
  name,
  email,
  initials,
  appearance,
  longContent,
}: Pick<UserMenuProps, "name" | "email" | "initials"> & {
  appearance: UserMenuAppearance;
  longContent?: boolean;
}) {
  const [location, setLocation] = useState("Rowanfield");
  return (
    <main className={styles.phone}>
      <VisuallyHidden render={<h1 />}>My account</VisuallyHidden>
      <div className={styles.phoneHeader} aria-live="polite">
        {location}
      </div>
      <div className={styles.phoneBody}>
        <UserMenuMe
          labels={userMenuMeLabels}
          name={name}
          email={email}
          initials={initials}
          appearance={appearance}
          summaries={{
            agents: longContent
              ? "Harbor, Tide, Quill and 12 more agents across Rowanfield Holdings International Research & Development"
              : "Harbor and Tide",
            notifications: "Waiting on you · digest 8:00 AM",
          }}
          actions={{
            agents: {
              onSelect: () => {
                setLocation("My agents");
              },
            },
            notifications: {
              onSelect: () => {
                setLocation("Notifications");
              },
            },
            sessions: {
              onSelect: () => {
                setLocation("Where you're signed in");
              },
            },
            help: {
              onSelect: () => {
                setLocation("Help");
              },
            },
            signOut: {
              onSelect: () => {
                setLocation("Signed out");
              },
            },
          }}
        />
      </div>
    </main>
  );
}

const meta = {
  title: "Blocks/Shell/UserMenu",
  component: UserMenu,
  tags: ["autodocs"],
  args: {
    ...elena,
    label: "E Elena account menu",
    labels: userMenuLabels,
    railLabel: "Elena",
  },
  render: function Render(args) {
    return <RailExample {...args} appearance={useStoryAppearance()} />;
  },
} satisfies Meta<typeof UserMenu>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {};

export const Open: Story = { args: { defaultOpen: true } };

export const LongContent: Story = {
  args: {
    ...longIdentity,
    label: "M Maximiliana account menu",
    railLabel: "Maximiliana",
    defaultOpen: true,
  },
};

export const PhoneMe: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: function Render(args) {
    return <PhoneExample {...args} appearance={useStoryAppearance()} />;
  },
};

export const OpenOnPhone: Story = {
  ...PhoneMe,
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(
      await canvas.findByRole("button", { name: /^Appearance/ }),
    );
  },
};

export const LongContentOnPhone: Story = {
  ...PhoneMe,
  args: longIdentity,
  render: function Render(args) {
    return (
      <PhoneExample {...args} appearance={useStoryAppearance()} longContent />
    );
  },
};

export const DisabledAction: Story = {
  args: { defaultOpen: true, actions: { settings: { disabled: true } } },
};

export const ChildItems: Story = {
  args: {
    defaultOpen: true,
    label: "MC account menu",
    name: "Elena Ortiz",
    email: "elena.ortiz@rowanfield.example",
    initials: "MC",
    children: (
      <>
        <MenuItem value="account">Settings</MenuItem>
        <MenuItem value="notifications">Email notifications</MenuItem>
        <MenuSeparator />
        <MenuItem value="sign-out">Sign out</MenuItem>
      </>
    ),
  },
  render: (args) => (
    <main>
      <VisuallyHidden render={<h1 />}>Account menu</VisuallyHidden>
      <UserMenu {...args} />
    </main>
  ),
};

export const SettingsIndexOnAPhone: StoryObj = {
  globals: { viewport: { value: "phone" } },
  render: () => (
    <main className={styles.phone} aria-labelledby="settings-index">
      <VisuallyHidden render={<h1 id="settings-index" />}>
        Settings
      </VisuallyHidden>
      <UserMenuMe
        {...elena}
        labels={userMenuMeLabels}
        settingsIndex={{
          profileLabel: "Profile",
          profileHref: "/settings/profile",
          appearanceHref: "/settings/appearance",
          developer: [
            { id: "tokens", label: "Tokens", href: "/settings/tokens" },
            { id: "webhooks", label: "Webhooks", href: "/settings/webhooks" },
            {
              id: "api-reference",
              label: "API reference",
              href: "/api",
              external: true,
            },
            {
              id: "plugin-commands",
              label: "Plugin commands",
              href: "/settings/plugin-commands",
              external: true,
            },
          ],
          helpLine: (
            <a href="mailto:help@lorebay.example.com">
              Email us help@lorebay.example.com
            </a>
          ),
          onNavigate: (event) => {
            event.preventDefault();
          },
        }}
        summaries={{
          agents: "Harbor and Tide · 2 waiting",
          sessions: "3 active browsers",
          notifications:
            "Waiting on you · Weekly on Monday at 8:00 AM · Александра Вишневская-Ковальчик",
        }}
        actions={{
          agents: { href: "/agents" },
          notifications: { href: "/settings/notifications" },
          sessions: { href: "/settings/security#sessions" },
          help: {},
          signOut: {},
        }}
      />
    </main>
  ),
};
