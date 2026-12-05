import {
  AccountStoryPhone,
  SecondStepStory,
} from "../../../../sample/account-story";
import type { Meta, StoryObj } from "@storybook/react-vite";

const meta = {
  title: "Account/Accounts/Sign in/Second step",
  component: SecondStepStory,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof SecondStepStory>;
export default meta;
type Story = StoryObj<typeof meta>;

function story(state: string, phone = false): Story {
  return {
    args: { state },
    render:
      state === "phone"
        ? (args) => (
            <AccountStoryPhone>
              <meta.component {...args} />
            </AccountStoryPhone>
          )
        : undefined,
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}

export const Default: Story = {
  ...story("default"),
  name: "Sign in, the second step",
};
export const DefaultPhone: Story = {
  ...story("default", true),
  name: "Sign in, the second step on a phone",
};

export const ImmediatelyRefused: Story = {
  ...story("immediate-refusal"),
  name: "Retry after immediate refusal",
};

export const FromLink: Story = {
  ...story("from-link"),
  name: "Returning to a Lorebay link",
};
export const FromLinkPhone: Story = {
  ...story("from-link", true),
  name: "Returning to a Lorebay link on a phone",
};

export const FreshSignIn: Story = {
  ...story("fresh-sign-in"),
  name: "Returning to an action",
};
export const FreshSignInPhone: Story = {
  ...story("fresh-sign-in", true),
  name: "Returning to an action on a phone",
};

export const WrongCode: Story = { ...story("wrong-code"), name: "Wrong code" };
export const WrongCodePhone: Story = {
  ...story("wrong-code", true),
  name: "Wrong code on a phone",
};

export const BackupCode: Story = {
  ...story("backup-code"),
  name: "Backup code",
};
export const BackupCodePhone: Story = {
  ...story("backup-code", true),
  name: "Backup code on a phone",
};

export const InvalidBackup: Story = {
  ...story("invalid-backup"),
  name: "Wrong backup code",
};
export const InvalidBackupPhone: Story = {
  ...story("invalid-backup", true),
  name: "Wrong backup code on a phone",
};

export const LastBackup: Story = {
  ...story("last-backup"),
  name: "Last backup code",
};
export const LastBackupPhone: Story = {
  ...story("last-backup", true),
  name: "Last backup code on a phone",
};

export const Locked: Story = { ...story("locked"), name: "Locked" };
export const LockedPhone: Story = {
  ...story("locked", true),
  name: "Locked on a phone",
};

export const LostPhone: Story = {
  ...story("lost-phone"),
  name: "Lost phone with no backup code",
};
export const LostPhonePhone: Story = {
  ...story("lost-phone", true),
  name: "Lost phone with no backup code on a phone",
};

export const Verifying: Story = {
  ...story("verifying"),
  name: "Checking the code",
};
export const VerifyingPhone: Story = {
  ...story("verifying", true),
  name: "Checking the code on a phone",
};

export const RefusedSave: Story = {
  ...story("refused-save"),
  name: "Couldn’t check the code",
};
export const RefusedSavePhone: Story = {
  ...story("refused-save", true),
  name: "Couldn’t check the code on a phone",
};

export const Loading: Story = { ...story("loading"), name: "Loading" };
export const LoadingPhone: Story = {
  ...story("loading", true),
  name: "Loading on a phone",
};

export const Offline: Story = { ...story("offline"), name: "Offline" };
export const OfflinePhone: Story = {
  ...story("offline", true),
  name: "Offline on a phone",
};

export const NotFound: Story = { ...story("not-found"), name: "Not found" };
export const NotFoundPhone: Story = {
  ...story("not-found", true),
  name: "Not found on a phone",
};

export const NoAccess: Story = { ...story("no-access"), name: "No access" };
export const NoAccessPhone: Story = {
  ...story("no-access", true),
  name: "No access on a phone",
};

export const WorstCase: Story = { ...story("worst-case"), name: "Worst case" };
export const WorstCasePhone: Story = {
  ...story("worst-case", true),
  name: "Worst case on a phone",
};

export const Phone: Story = { ...story("phone", true), name: "Phone" };
