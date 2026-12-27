import { expect, fireEvent, waitFor, within } from "storybook/test";
import { refuseClipboard } from "../../../../sample/story-clipboard";
import {
  AccountStoryPhone,
  TokensStory,
} from "../../../../sample/account-story";
import type { Meta, StoryObj } from "@storybook/react-vite";

const meta = {
  title: "Account/Accounts/Tokens",
  component: TokensStory,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof TokensStory>;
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

export const Default: Story = { ...story("default"), name: "Settings, Tokens" };
export const DefaultPhone: Story = {
  ...story("default", true),
  name: "Settings, Tokens on a phone",
};

export const SignInAccountRemoved: Story = {
  ...story("fresh-policy-namespace"),
  name: "Account becomes unavailable during sign-in",
};
export const SignInSpaceRemoved: Story = {
  ...story("fresh-policy-space"),
  name: "Space becomes unavailable during sign-in",
};
export const SignInScopeRestricted: Story = {
  ...story("fresh-policy-scope"),
  name: "Access changes during sign-in",
};
export const SignInExpiryRemoved: Story = {
  ...story("fresh-policy-expiry"),
  name: "Expiry becomes unavailable during sign-in",
};

export const NoneYet: Story = { ...story("none-yet"), name: "None yet" };
export const NoneYetPhone: Story = {
  ...story("none-yet", true),
  name: "None yet on a phone",
};

export const NothingYet: Story = {
  ...story("nothing-yet"),
  name: "Nothing yet",
  tags: ["rtl"],
};
export const NothingYetPhone: Story = {
  ...story("nothing-yet", true),
  name: "Nothing yet on a phone",
  tags: ["rtl"],
};

export const NewToken: Story = { ...story("new-token"), name: "New token" };
export const NewTokenPhone: Story = {
  ...story("new-token", true),
  name: "New token on a phone",
};

export const ShownOnce: Story = { ...story("shown-once"), name: "Shown once" };
export const ShownOncePhone: Story = {
  ...story("shown-once", true),
  name: "Shown once on a phone",
};

export const Expiring: Story = { ...story("expiring"), name: "Expiring" };
export const ExpiringPhone: Story = {
  ...story("expiring", true),
  name: "Expiring on a phone",
};

export const Detail: Story = { ...story("detail"), name: "Token details" };
export const DetailPhone: Story = {
  ...story("detail", true),
  name: "Token details on a phone",
};

export const Revoke: Story = { ...story("revoke"), name: "Revoke" };
export const RevokePhone: Story = {
  ...story("revoke", true),
  name: "Revoke on a phone",
};

export const Revoked: Story = { ...story("revoked"), name: "Revoked" };
export const RevokedPhone: Story = {
  ...story("revoked", true),
  name: "Revoked on a phone",
};

export const OrgRuleRefuses: Story = {
  ...story("org-rule-refuses"),
  name: "Org rule refuses",
};
export const OrgRuleRefusesPhone: Story = {
  ...story("org-rule-refuses", true),
  name: "Org rule refuses on a phone",
};

export const OrgRuleChanged: Story = {
  ...story("org-rule-changed"),
  name: "Org rule changed during creation",
};
export const OrgRuleChangedPhone: Story = {
  ...story("org-rule-changed", true),
  name: "Org rule changed during creation on a phone",
};

export const AdminOk: Story = {
  ...story("admin-ok"),
  name: "New token that needs an admin’s OK",
};
export const AdminOkPhone: Story = {
  ...story("admin-ok", true),
  name: "New token that needs an admin’s OK on a phone",
};

export const Refused: Story = { ...story("refused"), name: "Creation refused" };
export const RefusedPhone: Story = {
  ...story("refused", true),
  name: "Creation refused on a phone",
};

export const Waiting: Story = {
  ...story("waiting"),
  name: "Waiting for an admin’s OK",
};
export const WaitingPhone: Story = {
  ...story("waiting", true),
  name: "Waiting for an admin’s OK on a phone",
};

export const Approved: Story = {
  ...story("approved"),
  name: "Approved by an admin",
};
export const ApprovedPhone: Story = {
  ...story("approved", true),
  name: "Approved by an admin on a phone",
};

export const Declined: Story = {
  ...story("declined"),
  name: "Declined by an admin",
};
export const DeclinedPhone: Story = {
  ...story("declined", true),
  name: "Declined by an admin on a phone",
};

export const Held: Story = {
  ...story("held"),
  name: "Held for two-step sign-in",
};
export const HeldPhone: Story = {
  ...story("held", true),
  name: "Held for two-step sign-in on a phone",
};

export const Stopped: Story = {
  ...story("stopped"),
  name: "Stopped after leaving a space",
};
export const StoppedPhone: Story = {
  ...story("stopped", true),
  name: "Stopped after leaving a space on a phone",
};

export const SpaceViewer: Story = {
  ...story("space-viewer"),
  name: "Viewer in a space",
};
export const SpaceViewerPhone: Story = {
  ...story("space-viewer", true),
  name: "Viewer in a space on a phone",
};

export const MaxExpiry: Story = {
  ...story("max-expiry"),
  name: "Organization expiry limit",
};
export const MaxExpiryPhone: Story = {
  ...story("max-expiry", true),
  name: "Organization expiry limit on a phone",
};

export const FreshSignIn: Story = {
  ...story("fresh-sign-in"),
  name: "Fresh sign-in",
};
export const FreshSignInPhone: Story = {
  ...story("fresh-sign-in", true),
  name: "Fresh sign-in before a new token on a phone",
};

export const FreshSignInNoCode: Story = {
  ...story("fresh-sign-in-no-code"),
  name: "Fresh sign-in without two-step",
};
export const FreshSignInNoCodePhone: Story = {
  ...story("fresh-sign-in-no-code", true),
  name: "Fresh sign-in without two-step on a phone",
};

export const SecondStep: Story = {
  ...story("second-step"),
  name: "Verify the fresh sign-in",
};
export const SecondStepPhone: Story = {
  ...story("second-step", true),
  name: "Verify the fresh sign-in on a phone",
};

export const Terminal: Story = {
  ...story("terminal"),
  name: "Command-line sign-in",
};
export const TerminalPhone: Story = {
  ...story("terminal", true),
  name: "Command-line sign-in on a phone",
};

export const SignOut: Story = {
  ...story("sign-out"),
  name: "Sign out a terminal",
};
export const SignOutPhone: Story = {
  ...story("sign-out", true),
  name: "Sign out a terminal on a phone",
};

export const SignedOut: Story = {
  ...story("signed-out"),
  name: "Terminal signed out",
};
export const SignedOutPhone: Story = {
  ...story("signed-out", true),
  name: "Terminal signed out on a phone",
};

export const NoMatch: Story = {
  ...story("no-match"),
  name: "No matching tokens",
};
export const NoMatchPhone: Story = {
  ...story("no-match", true),
  name: "No matching tokens on a phone",
};

export const Reference: Story = {
  ...story("reference"),
  name: "What a token can read and write",
};
export const ReferencePhone: Story = {
  ...story("reference", true),
  name: "What a token can read and write on a phone",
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

export const OnceTokenCopyRefused: Story = {
  ...ShownOnce,
  name: "One-time token copy refused",
  beforeEach: refuseClipboard,
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    const receipt = await page.findByRole("dialog", { name: "Token created" });
    const dialog = within(receipt);
    const value = receipt.querySelector("code")?.textContent;
    await expect(value).toBeTruthy();
    const copy = dialog.getByRole("button", { name: "Copy" });
    await userEvent.click(copy);
    await waitFor(async () => {
      await expect(copy).toHaveAttribute("data-copy-state", "failed");
      await expect(canvasElement.ownerDocument.getSelection()?.toString()).toBe(
        value,
      );
    });
    await fireEvent.copy(receipt);
    await waitFor(async () => {
      await expect(
        dialog.getByText("Copied. It won't be shown again."),
      ).toBeVisible();
    });
    await userEvent.click(dialog.getByRole("button", { name: "Done" }));
    await waitFor(async () => {
      await expect(
        page.queryByRole("dialog", { name: "Token created" }),
      ).toBeNull();
    });
  },
};
