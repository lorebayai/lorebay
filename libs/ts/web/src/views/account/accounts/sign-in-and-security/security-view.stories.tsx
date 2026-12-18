import { useMedia } from "@lorebay/ui/goal-live-road";
import { useState } from "react";
import { expect, fireEvent, waitFor, within } from "storybook/test";
import { setupData, previewFirstCodes } from "../../../../sample/account";
import { settingsStoryFrame } from "../../../../sample/settings";
import { refuseClipboard } from "../../../../sample/story-clipboard";
import {
  AccountStoryPhone,
  SecurityStory,
} from "../../../../sample/account-story";
import { settingsCompactViewport } from "../../../../shell/settings-frame";
import type { BrowserSession, SecurityDialog } from "./security-model";
import { SecurityView } from "./security-view";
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
  name: "Scan from another device",
};
export const SetupQrPhone: Story = {
  ...story("setup-qr", true),
  name: "Scan from another device on a phone",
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

const staticSecurityFrame = settingsStoryFrame(undefined, {
  onNavigate: () => {},
  singleKeyShortcuts: false,
  onSingleKeyShortcutsChange: () => {},
});

function SingleBrowserSignOutExample() {
  const compact = useMedia(settingsCompactViewport);
  const [browsers, setBrowsers] = useState<readonly BrowserSession[]>([
    {
      id: "current",
      name: "Chrome on macOS",
      lastSignIn: "today",
      current: true,
      live: true,
    },
    {
      id: "firefox-1",
      name: "Firefox on Linux",
      lastSignIn: "yesterday",
      live: true,
    },
    {
      id: "safari-signed-out",
      name: "Safari on iOS",
      lastSignIn: "Dec 12",
      mobile: true,
      live: false,
    },
  ]);
  const [dialog, setDialog] = useState<SecurityDialog>();
  const [feedback, setFeedback] = useState<string>();

  return (
    <main>
      <SecurityView
        compact={compact}
        frame={staticSecurityFrame}
        guardChange={(change) => change}
        methods={[]}
        browsers={browsers}
        supportsSecondStep={false}
        tokenCount={0}
        showSecurityEmails={false}
        dialog={dialog}
        feedback={feedback}
        onOpen={(change) => {
          setFeedback(undefined);
          if (change.kind === "sign-out-browser") {
            setDialog({ kind: "sign-out-browser", session: change.session });
          } else if (change.kind === "sign-out") {
            setDialog({ kind: "sign-out" });
          }
        }}
        onClose={() => {
          setDialog(undefined);
        }}
        onQrOpenChange={() => {}}
        onSubmit={(action) => {
          if (action.kind === "sign-out-browser") {
            setBrowsers((items) =>
              items.map((item) =>
                item.id === action.id ? { ...item, live: false } : item,
              ),
            );
            setDialog(undefined);
            setFeedback("Signed out Firefox on Linux.");
          }
        }}
        onRetry={() => {}}
        onBack={() => {}}
      />
    </main>
  );
}

export const SingleBrowserAndSignedOutRows: Story = {
  ...story("default"),
  name: "Single browser sign-out and signed-out rows",
  render: () => <SingleBrowserSignOutExample />,
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await expect(
      canvas.queryByRole("heading", { name: "Ways to sign in" }),
    ).toBeNull();
    await expect(
      canvas.queryByText("Security emails are always sent."),
    ).toBeNull();
    await expect(canvas.getByText("Signed out")).toBeVisible();
    await userEvent.click(
      canvas.getByRole("button", { name: "Sign out Firefox on Linux" }),
    );
    const alertDialog = await page.findByRole("alertdialog", {
      name: "Sign out Firefox on Linux?",
    });
    await userEvent.click(
      within(alertDialog).getByRole("button", { name: "Sign out browser" }),
    );
    await expect(
      canvas.getByText("This is the only browser signed in."),
    ).toBeVisible();
  },
};
