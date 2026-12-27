import type { Meta, StoryObj } from "@storybook/react-vite";
import { ChevronRight, Monitor, Smartphone, Tag } from "lucide-react";
import { Icon } from "../../icon";
import { Button } from "../../primitives/button";
import { Card } from "../../primitives/card";
import { IconButton } from "../../primitives/icon-button";
import { Tile } from "../../primitives/tile";
import { Switch, SwitchThumb } from "../../primitives/switch";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import styles from "./settings-row-stories.module.css";
import {
  SettingsRow,
  SettingsRows,
  type SettingsRowProps,
} from "./settings-row";

type Args = Required<Pick<SettingsRowProps, "variant">>;

const meta = {
  title: "Patterns/SettingsRow",
  component: SettingsRow,
  tags: ["autodocs"],
  decorators: [
    (Story) => (
      <div className={styles.example}>
        <Story />
      </div>
    ),
  ],
  args: { variant: "columns" },
  parameters: { controls: { include: ["variant"] } },
} satisfies Meta<typeof SettingsRow>;

export default meta;
type Story = StoryObj<Args>;

export const Membership: Story = {
  render: () => (
    <SettingsRow
      variant="membership"
      label="Crew launch"
      leading={<Tile icon={Tag} />}
      value="Contributor"
      action={<IconButton icon={ChevronRight} label="Open Crew launch" />}
    />
  ),
};

export const LongMembershipOnPhone: Story = {
  render: () => (
    <SettingsRow
      variant="membership"
      label="Kundendienstvereinbarungsdokumentationsfreigabe · إطلاق الخدمة"
      leading={<Tile icon={Tag} />}
      value="Contributor"
      action={
        <IconButton icon={ChevronRight} label="Open field-service launch" />
      }
    />
  ),
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ThreeColumns: Story = {
  render: ({ variant }) => (
    <SettingsRow
      variant={variant}
      leading={<Icon icon={Smartphone} />}
      label="Authenticator app"
      value="On since Sep 4"
      action={<Button>Remove</Button>}
    />
  ),
};

export const Stacked: Story = { ...ThreeColumns, args: { variant: "stacked" } };

export const DisabledWithReason: Story = {
  render: ({ variant }) => (
    <SettingsRow
      variant={variant}
      label="Google"
      value="elena@rowanfield.example"
      reason="You can't unlink your only way to sign in."
    />
  ),
};

export const Empty: Story = {
  render: ({ variant }) => (
    <SettingsRow
      variant={variant}
      empty
      value="No tokens yet"
      action={<Button>New token</Button>}
    />
  ),
};

export const ThisBrowser: Story = {
  render: ({ variant }) => (
    <SettingsRow
      variant={variant}
      leading={<Icon icon={Monitor} />}
      label="Chrome on macOS"
      value="This browser"
    />
  ),
};

function NotificationRow({
  variant,
  saveState,
}: Args & { saveState?: SettingsRowProps["saveState"] }) {
  return (
    <SettingsRow
      variant={variant}
      label="Request emails"
      value="When something waits on me"
      saveState={saveState}
      action={
        <Switch aria-label="Request emails" defaultChecked={saveState == null}>
          <SwitchThumb />
        </Switch>
      }
    />
  );
}

export const WithSwitch: Story = {
  render: ({ variant }) => <NotificationRow variant={variant} />,
};
export const Saving: Story = {
  render: ({ variant }) => (
    <NotificationRow variant={variant} saveState="saving" />
  ),
};
export const Saved: Story = {
  render: ({ variant }) => (
    <NotificationRow variant={variant} saveState="saved" />
  ),
};

export const WorstCase: Story = {
  render: ({ variant }) => (
    <SettingsRow
      variant={variant}
      label="Aleksandra Wiśniewska-Kowalczyk"
      value="aleksandra.wisniewska-kowalczyk@northwind-industries.example.com"
      hint="A link goes to both addresses to confirm."
      action={<Button>Change</Button>}
    />
  ),
};

export const OnPhone: Story = {
  ...WorstCase,
  args: { variant: "stacked" },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Profile: Story = {
  render: () => (
    <main>
      <VisuallyHidden render={<h1 />}>Profile settings rows</VisuallyHidden>
      <SettingsRow
        variant="profile"
        label="Username"
        value="lorebay.example.com/elena"
        hint="Old links keep working, and nobody else can take the old username. Your tokens, webhooks, and agents keep working."
        action={<Button variant="ghost">Edit</Button>}
      />
      <SettingsRow
        variant="profile"
        label="Email"
        value="elena.ortiz.operations.lead-release-coordination@rowanfield.example"
        stackValue
        action={<Button variant="ghost">Edit</Button>}
      />
    </main>
  ),
};

export const ProfileOnPhone: Story = {
  ...Profile,
  globals: { viewport: { value: "phone", isRotated: false } },
};

function RowAction({ children }: { children: string }) {
  return (
    <Button variant="ghost" size="page-action">
      {children}
    </Button>
  );
}

export const SharedLabelColumn: Story = {
  tags: ["rtl"],
  render: () => (
    <Card size="tight">
      <SettingsRows>
        <SettingsRow
          variant="profile"
          label="Username"
          value="lorebay.example.com/elena"
          action={<RowAction>Edit</RowAction>}
        />
        <SettingsRow
          variant="profile"
          label="Time zone"
          value="Berlin, Europe"
          action={<RowAction>Edit</RowAction>}
        />
        <SettingsRow
          variant="profile"
          label="Address for security notices"
          value="elena.ortiz.operations.lead-release-coordination@rowanfield.example"
          hint="A link goes to the new address to confirm."
          action={<RowAction>Edit</RowAction>}
        />
        <SettingsRow
          variant="profile"
          label="Delete account"
          value={null}
          action={<RowAction>Delete my account…</RowAction>}
        />
        <SettingsRow
          variant="sign-in"
          label="Google"
          value="elena@rowanfield.example"
          reason="You can't unlink your only way to sign in."
        />
      </SettingsRows>
    </Card>
  ),
};

export const SharedLabelColumnOnPhone: Story = {
  ...SharedLabelColumn,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SignInMethod: Story = {
  args: { variant: "sign-in" },
  render: ({ variant }) => (
    <SettingsRow
      variant={variant}
      label="Email and password"
      value="Changed Oct 2"
      action={
        <Button variant="ghost" size="page-action">
          Change password…
        </Button>
      }
    />
  ),
};

export const OnlySignInMethodOnPhone: Story = {
  args: { variant: "sign-in" },
  globals: { viewport: { value: "phone", isRotated: false } },
  render: ({ variant }) => (
    <SettingsRow
      variant={variant}
      stackValue
      label="Google"
      value="elena.ortiz.product.operations@rowanfield.design.example"
      reason="You can't unlink your only way to sign in."
    />
  ),
};
