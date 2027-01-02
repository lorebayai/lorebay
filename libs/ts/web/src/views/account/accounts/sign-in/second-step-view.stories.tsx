import {
  AccountStoryPhone,
  SecondStepStory,
} from "../../../../sample/account-story";
import type { Meta, StoryObj } from "@storybook/react-vite";
import type { ComponentProps } from "react";
import { action } from "storybook/actions";
import { expect, within } from "storybook/test";
import {
  authenticatorCodeRule,
  codeSetup,
  previewCode,
  previewFirstCodes,
  setupData,
} from "../../../../sample/account";
import { AuthenticatorSetupView } from "../sign-in-and-security/security-dialogs";
import { scaleStoryRootText } from "../../../../sample/story-appearance";
import {
  SaveBackupCodesView,
  SecondStepView,
  SetUpAgainView,
} from "./second-step-view";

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

const phoneGlobals = { viewport: { value: "phone", isRotated: false } };
const controls = { action: action("Submit") };
const signIn = "#sign-in";

export const EmptyCode: Story = {
  ...story("default"),
  name: "No code typed",
  render: () => (
    <SecondStepView
      verification={{ kind: "wrong" }}
      refusal="Enter a code."
      codeRules={{
        authenticator: authenticatorCodeRule,
        backup: "Enter one of your saved backup codes.",
      }}
      methodHref="#backup"
      controls={controls}
      onVerify={action("Verify")}
      onEdit={action("Edit")}
      onRetry={action("Retry")}
    />
  ),
};

export const SetUpAgain: Story = {
  ...story("default"),
  name: "Signed in with a backup code",
  render: () => <SetUpAgainView backHref={signIn} controls={controls} />,
};
export const SetUpAgainPhone: Story = {
  ...SetUpAgain,
  name: "Signed in with a backup code on a phone",
  globals: phoneGlobals,
};
export const SetUpAgainRefused: Story = {
  ...story("default"),
  name: "The new setup was refused",
  render: () => (
    <SetUpAgainView
      backHref={signIn}
      controls={controls}
      notice={{ message: "That sign-in expired. Sign in again." }}
    />
  ),
};

const setup = setupData;
const keyOnly = {
  setup: { ...setup, qrPayload: undefined, authenticatorHref: undefined },
};

function setUpStory(
  phone: boolean,
  props: Partial<ComponentProps<typeof AuthenticatorSetupView>> = {},
): Story {
  return {
    ...story("default", phone),
    render: () => (
      <AuthenticatorSetupView
        recovery
        phone={phone}
        setup={setup}
        controls={controls}
        backHref={signIn}
        onClose={action("Close")}
        onVerify={action("Verify")}
        {...props}
      />
    ),
  };
}

export const NewAuthenticator: Story = {
  ...setUpStory(false),
  name: "New authenticator",
};
export const NewAuthenticatorPhone: Story = {
  ...setUpStory(true),
  name: "New authenticator on a phone",
};
export const NewAuthenticatorQrPhone: Story = {
  ...setUpStory(true, { setup: { ...setup, initialManual: true } }),
  name: "New authenticator, the key open on a phone",
};
export const NewAuthenticatorKeyOnly: Story = {
  ...setUpStory(false, keyOnly),
  name: "New authenticator, the key alone",
};
export const NewAuthenticatorKeyOnlyPhone: Story = {
  ...setUpStory(true, keyOnly),
  name: "New authenticator, the key alone on a phone",
};
export const NewAuthenticatorRefused: Story = {
  ...setUpStory(false, {
    setup: { ...codeSetup, verification: { status: "wrong" } },
  }),
  name: "New authenticator, wrong code",
};
export const NewAuthenticatorRefusedPhone: Story = {
  ...setUpStory(true, {
    setup: { ...codeSetup, verification: { status: "wrong" } },
  }),
  name: "New authenticator, wrong code on a phone",
};

export const NewAuthenticatorCode: Story = {
  ...setUpStory(false, {
    setup: { ...codeSetup, verification: { value: previewCode.slice(0, 4) } },
  }),
  name: "New authenticator, code entered",
};

export const NewAuthenticatorEmptyPhone: Story = {
  ...setUpStory(true, { setup: codeSetup }),
  name: "New authenticator, no code typed on a phone",
};

export const SaveBackupCodes: Story = {
  ...story("default"),
  name: "New backup codes",
  render: () => (
    <SaveBackupCodesView codes={previewFirstCodes} nextHref="#home" />
  ),
};
export const SaveBackupCodesPhone: Story = {
  ...SaveBackupCodes,
  name: "New backup codes on a phone",
  globals: phoneGlobals,
};
export const SaveBackupCodesWithoutScript: Story = {
  ...story("default"),
  name: "New backup codes without script",
  render: () => (
    <SaveBackupCodesView
      codes={previewFirstCodes}
      copyable={false}
      nextHref="#home"
    />
  ),
};

export const SaveBackupCodesWithoutScriptAtDoubleText: Story = {
  ...SaveBackupCodesWithoutScript,
  name: "Save backup codes without script on a phone at 200 percent text size",
  globals: phoneGlobals,
  beforeEach: () => scaleStoryRootText(2),
};

export const NewAuthenticatorNoScript: Story = {
  ...setUpStory(false, { native: true }),
  name: "New authenticator without script",
};

export const NewAuthenticatorLocked: Story = {
  ...setUpStory(false, {
    setup: {
      ...codeSetup,
      verification: { status: "locked", retryTime: "Jan 2, 12:01 AM" },
    },
  }),
  name: "New authenticator locked",
};

export const NewAuthenticatorLockWithoutTime: Story = {
  ...setUpStory(true, {
    setup: { ...codeSetup, verification: { status: "locked" } },
  }),
  name: "New authenticator locked without a time",
};

export const LockedWithoutTime: Story = {
  ...story("locked-no-time"),
  name: "Locked without a retry time",
};

export const NewAuthenticatorUnlocked: Story = {
  ...story("setup-unlocked"),
  name: "New authenticator after its lock expires",
  play: async ({ canvasElement }) => {
    const page = within(canvasElement);
    const code = await page.findByLabelText("Code from your authenticator app");
    await expect(code).toHaveValue("");
    await expect(code).toHaveFocus();
  },
};
