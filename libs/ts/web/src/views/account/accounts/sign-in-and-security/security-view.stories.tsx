import { expect, fireEvent, waitFor, within } from "storybook/test";
import {
  previewFirstCodes,
  previewWrongCode,
  setupData,
  wrongAuthenticator,
} from "../../../../sample/account";
import { refuseClipboard } from "../../../../sample/story-clipboard";
import { scaleStoryRootText } from "../../../../sample/story-appearance";
import {
  AccountStoryPhone,
  AccountStoryNumberKeys,
  SecurityStory,
} from "../../../../sample/account-story";
import type { Meta, StoryObj } from "@storybook/react-vite";

const meta = {
  title: "Account/Accounts/Sign in and security",
  component: SecurityStory,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof SecurityStory>;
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
  name: "Settings, sign-in and security",
};
export const DefaultPhone: Story = {
  ...story("default", true),
  name: "Settings, sign-in and security on a phone",
};

export const Sessions: Story = {
  ...story("sessions"),
  name: "Where you’re signed in",
};
export const SessionsLoading: Story = {
  ...story("sessions-loading"),
  name: "Where you’re signed in after loading",
};
export const BackupContinuity: Story = {
  ...story("backup-continuity"),
  name: "Save backup codes across reconnect",
};

export const Setup: Story = {
  ...story("setup"),
  name: "Set up two-step sign-in",
};
export const SetupPhone: Story = {
  ...story("setup", true),
  name: "Set up two-step sign-in on a phone",
};

export const SetupQr: Story = {
  ...story("setup-qr"),
  name: "Scan with the setup key open",
};
export const SetupQrPhone: Story = {
  ...story("setup-qr", true),
  name: "Scan with the setup key open on a phone",
};

export const WrongCode: Story = {
  ...story("wrong-code"),
  name: "Wrong authenticator code",
};
export const WrongCodePhone: Story = {
  ...story("wrong-code", true),
  name: "Wrong authenticator code on a phone",
};

export const LockedCode: Story = {
  ...story("locked-code"),
  name: "Authenticator code locked",
};
export const LockedCodePhone: Story = {
  ...story("locked-code", true),
  name: "Authenticator code locked on a phone",
};

export const BackupCodes: Story = {
  ...story("backup-codes"),
  name: "Save your backup codes",
};
export const BackupCodesPhone: Story = {
  ...story("backup-codes", true),
  name: "Save your backup codes on a phone",
};

export const On: Story = { ...story("on"), name: "Two-step on" };
export const OnPhone: Story = {
  ...story("on", true),
  name: "Two-step on on a phone",
};

export const Required: Story = {
  ...story("required"),
  name: "Required by an org",
};
export const RequiredPhone: Story = {
  ...story("required", true),
  name: "Required by an org on a phone",
};

export const Recover: Story = {
  ...story("recover"),
  name: "Set up a new authenticator after a backup code",
};
export const RecoverPhone: Story = {
  ...story("recover", true),
  name: "Set up a new authenticator after a backup code on a phone",
};

export const RecoverLast: Story = {
  ...story("recover-last"),
  name: "Set up a new authenticator after the last backup code",
};
export const RecoverLastPhone: Story = {
  ...story("recover-last", true),
  name: "Set up a new authenticator after the last backup code on a phone",
};

export const Recovered: Story = {
  ...story("recovered"),
  name: "New authenticator set up",
};
export const RecoveredPhone: Story = {
  ...story("recovered", true),
  name: "New authenticator set up on a phone",
};

export const RecoveredLast: Story = {
  ...story("recovered-last"),
  name: "New authenticator with no backup codes left",
};
export const RecoveredLastPhone: Story = {
  ...story("recovered-last", true),
  name: "New authenticator with no backup codes left on a phone",
};

export const OnlyMethod: Story = {
  ...story("only-method"),
  name: "Only one way to sign in",
};
export const OnlyMethodPhone: Story = {
  ...story("only-method", true),
  name: "Only one way to sign in on a phone",
};

export const Remove: Story = {
  ...story("remove"),
  name: "Remove two-step sign-in",
};
export const RemovePhone: Story = {
  ...story("remove", true),
  name: "Remove two-step sign-in on a phone",
};

export const RemoveRequired: Story = {
  ...story("remove-required"),
  name: "Remove when orgs require two-step",
};
export const RemoveRequiredPhone: Story = {
  ...story("remove-required", true),
  name: "Remove when orgs require two-step on a phone",
};

export const NewCodes: Story = {
  ...story("new-codes"),
  name: "Make new backup codes",
};
export const NewCodesPhone: Story = {
  ...story("new-codes", true),
  name: "Make new backup codes on a phone",
};

export const CurrentOnly: Story = {
  ...story("current-only"),
  name: "Only this browser",
};
export const CurrentOnlyPhone: Story = {
  ...story("current-only", true),
  name: "Only this browser on a phone",
};

export const UnknownBrowser: Story = {
  ...story("unknown-browser"),
  name: "Unknown browser and system",
};
export const UnknownBrowserPhone: Story = {
  ...story("unknown-browser", true),
  name: "Unknown browser and system on a phone",
};

export const NoTokens: Story = {
  ...story("no-tokens"),
  name: "No personal tokens",
};
export const NoTokensPhone: Story = {
  ...story("no-tokens", true),
  name: "No personal tokens on a phone",
};

export const SignOut: Story = {
  ...story("sign-out"),
  name: "Sign out everywhere else",
};
export const SignOutPhone: Story = {
  ...story("sign-out", true),
  name: "Sign out everywhere else on a phone",
};

export const SignedOut: Story = {
  ...story("signed-out"),
  name: "Other browsers signed out",
};
export const SignedOutPhone: Story = {
  ...story("signed-out", true),
  name: "Other browsers signed out on a phone",
};

export const FreshSignIn: Story = {
  ...story("fresh-sign-in"),
  name: "Fresh sign-in required",
};
export const FreshSignInPhone: Story = {
  ...story("fresh-sign-in", true),
  name: "Fresh sign-in required on a phone",
};

export const SessionEnded: Story = {
  ...story("session-ended"),
  name: "Session ended",
};
export const SessionEndedPhone: Story = {
  ...story("session-ended", true),
  name: "Session ended on a phone",
};

export const SetPassword: Story = {
  ...story("set-password"),
  name: "Set a password",
};
export const SetPasswordPhone: Story = {
  ...story("set-password", true),
  name: "Set a password on a phone",
};

export const ChangePassword: Story = {
  ...story("change-password"),
  name: "Change password",
};
export const ChangePasswordPhone: Story = {
  ...story("change-password", true),
  name: "Change password on a phone",
};

export const LinkProvider: Story = {
  ...story("link-provider"),
  name: "Link GitHub",
};
export const LinkProviderPhone: Story = {
  ...story("link-provider", true),
  name: "Link GitHub on a phone",
};

export const LinkRefused: Story = {
  ...story("link-refused"),
  name: "Link refused",
};
export const LinkRefusedPhone: Story = {
  ...story("link-refused", true),
  name: "Link refused on a phone",
};

export const RefusedSave: Story = {
  ...story("refused-save"),
  name: "Password change refused",
};
export const RefusedSavePhone: Story = {
  ...story("refused-save", true),
  name: "Password change refused on a phone",
};

export const UnlinkProvider: Story = {
  ...story("unlink-provider"),
  name: "Unlink Google",
};
export const UnlinkProviderPhone: Story = {
  ...story("unlink-provider", true),
  name: "Unlink Google on a phone",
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

export const SetupKeyCopyRefused: Story = {
  ...Setup,
  name: "Setup key copy refused",
  beforeEach: refuseClipboard,
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "Can’t scan it?" }),
    );
    const copy = await page.findByRole("button", { name: "Copy setup key" });
    await userEvent.click(copy);
    await waitFor(async () => {
      await expect(copy).toHaveAttribute("data-copy-state", "failed");
      await expect(canvasElement.ownerDocument.getSelection()?.toString()).toBe(
        setupData.key.match(/.{1,4}/gu)?.join(" "),
      );
    });
  },
};

export const BackupCodesCopyRefused: Story = {
  ...BackupCodes,
  name: "Backup codes copy refused",
  beforeEach: refuseClipboard,
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    const codes = await page.findByRole("dialog", {
      name: "Save your backup codes",
    });
    const copy = within(codes).getByRole("button", { name: "Copy" });
    await userEvent.click(copy);
    await waitFor(async () => {
      await expect(copy).toHaveAttribute("data-copy-state", "failed");
      const selection = canvasElement.ownerDocument
        .getSelection()
        ?.toString()
        .trim();
      await expect(selection?.split(/\s+/u)).toEqual([...previewFirstCodes]);
    });
    await fireEvent.copy(codes);
    await userEvent.click(
      within(codes).getByRole("button", { name: "I saved them" }),
    );
    await waitFor(async () => {
      await expect(
        page.queryByRole("dialog", { name: "Save your backup codes" }),
      ).toBeNull();
    });
  },
};

export const EnterCode: Story = {
  ...story("setup-code"),
  name: "Enter the authenticator code",
};
export const EnterCodePhone: Story = {
  ...story("setup-code", true),
  name: "Enter the authenticator code on a phone",
};
export const CheckingCode: Story = {
  ...story("setup-checking"),
  name: "Checking the authenticator code",
};
export const CheckingCodePhone: Story = {
  ...story("setup-checking", true),
  name: "Checking the authenticator code on a phone",
};
export const LockedWithoutTime: Story = {
  ...story("locked-no-time"),
  name: "Authenticator code locked without a time",
};
export const NoAnswer: Story = {
  ...story("setup-no-answer"),
  name: "No answer from the account store",
};
export const OtherRefusal: Story = {
  ...story("setup-other"),
  name: "Account store refuses the change",
};
export const PlainCode: Story = {
  ...story("setup-plain"),
  name: "Enter a code from a store with another format",
};
export const KeyOnly: Story = {
  ...story("setup-no-link", true),
  name: "Only a setup key",
};
export const LongKey: Story = {
  ...story("setup-long", true),
  name: "Long account name and setup key",
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "Can’t scan it?" }),
    );
    const copy = await page.findByRole("button", { name: "Copy setup key" });
    const body = copy.closest('[data-slot="dialog-body"]');
    if (!body) throw new Error("Missing scan dialog body");
    await waitFor(async () => {
      await expect(body).not.toHaveAttribute("data-fade-after");
      await expect(copy.getBoundingClientRect().bottom).toBeLessThanOrEqual(
        body.getBoundingClientRect().bottom,
      );
    });
  },
};

export const ReturnToLongKey: Story = {
  ...LongKey,
  name: "Back to an open setup key on a short phone",
  tags: ["short-phone"],
  globals: { viewport: { value: "shortPhone", isRotated: false } },
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    const dialog = within(await page.findByRole("dialog"));
    await userEvent.click(
      await dialog.findByRole("button", { name: "Can’t scan it?" }),
    );
    await userEvent.click(
      await dialog.findByRole("button", { name: "I've added it" }),
    );
    await userEvent.click(
      await dialog.findByRole("button", { name: "Back", exact: true }),
    );
    const copy = await dialog.findByRole("button", { name: "Copy setup key" });
    const body = copy.closest('[data-slot="dialog-body"]');
    await waitFor(async () => {
      await expect(body).toHaveAttribute("data-fade-before");
      await expect(body).not.toHaveAttribute("data-fade-after");
    });
  },
};

export const SetupKeyCopied: Story = {
  ...SetupQrPhone,
  name: "Setup key copied on a phone",
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    const copy = await page.findByRole("button", { name: "Copy setup key" });
    await userEvent.click(copy);
    await waitFor(() =>
      expect(copy).toHaveAttribute("data-copy-state", "copied"),
    );
  },
};

export const CodeUnlocked: Story = {
  ...story("setup-unlocked"),
  name: "Authenticator code after its lock expires",
  play: async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    const code = await page.findByLabelText("Code from your authenticator app");
    await expect(code).toHaveValue("");
    await expect(code).toHaveFocus();
  },
};

export const WrongCodeTwice: Story = {
  ...EnterCode,
  name: "Authenticator code refused twice",
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    const code = await page.findByLabelText("Code from your authenticator app");
    for (let attempt = 0; attempt < 2; attempt++) {
      await userEvent.type(code, previewWrongCode);
      await expect(await page.findByRole("alert")).toHaveTextContent(
        wrongAuthenticator,
      );
      await expect(code).toHaveValue("");
      await expect(code).toHaveFocus();
    }
  },
};
export const NoBackupCodes: Story = {
  ...story("setup-no-backup"),
  name: "Setup without backup codes",
};
export const ReplacementCodes: Story = {
  ...story("replacement-codes"),
  name: "Save replacement backup codes",
};
export const SetupDone: Story = {
  ...story("setup-done"),
  name: "Two-step sign-in is on",
};
export const SetupDonePhone: Story = {
  ...story("setup-done", true),
  name: "Two-step sign-in is on on a phone",
};
export const FreshSignInLocked: Story = {
  ...story("fresh-locked"),
  name: "Fresh sign-in code locked",
};

export const PressedTooEarly: Story = {
  ...EnterCode,
  name: "Turn on pressed before six digits",
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: /^Turn on$/u }),
    );
    await expect(page.getByRole("alert")).toHaveTextContent(
      "Type all 6 digits",
    );
  },
};

export const ScanAtDoubleText: Story = {
  ...SetupPhone,
  name: "Scan at 200 percent text size",
  beforeEach: () => scaleStoryRootText(2),
};

export const BackupCodesAtDoubleText: Story = {
  ...BackupCodesPhone,
  name: "Save backup codes on a phone at 200 percent text size",
  beforeEach: () => scaleStoryRootText(2),
};

export const NewBackupCodesAtDoubleText: Story = {
  ...story("replacement-codes", true),
  name: "Save replacement codes on a phone at 200 percent text size",
  beforeEach: () => scaleStoryRootText(2),
};

export const PartialCode: Story = {
  ...story("setup-partial"),
  name: "Partially typed authenticator code",
  tags: ["rtl"],
};
export const PartialCodePhone: Story = {
  ...story("setup-partial", true),
  name: "Partially typed authenticator code on a phone",
  tags: ["rtl"],
};
export const LongLanguageScan: Story = {
  ...SetupQrPhone,
  name: "Scan in the longer test language on a phone",
  globals: { ...SetupQrPhone.globals, locale: "qaa" },
};
export const PhoneWithNumberKeys: Story = {
  ...PartialCodePhone,
  name: "Code above the number keyboard on a short phone",
  tags: ["short-phone"],
  globals: { viewport: { value: "shortPhone", isRotated: false } },
  render: (args) => (
    <>
      <SecurityStory {...args} />
      <AccountStoryNumberKeys />
    </>
  ),
  play: async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    const dialog = within(await page.findByRole("dialog"));
    const turnOn = await dialog.findByRole("button", { name: "Turn on" });
    const back = dialog.getByRole("button", { name: "Back" });
    await waitFor(async () => {
      const available = window.visualViewport?.height ?? window.innerHeight;
      await expect(turnOn.getBoundingClientRect().bottom).toBeLessThanOrEqual(
        available,
      );
      await expect(back.getBoundingClientRect().bottom).toBeLessThanOrEqual(
        available,
      );
    });
  },
};

export const AfterSetup: Story = {
  ...story("setup-complete"),
  name: "Security settings after setup",
};
export const AfterSetupPhone: Story = {
  ...story("setup-complete", true),
  name: "Security settings after setup on a phone",
};
