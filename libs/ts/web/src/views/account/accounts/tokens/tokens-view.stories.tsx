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

export const One: Story = { ...story("one"), name: "One token" };
export const Many: Story = { ...story("many"), name: "Many tokens" };
export const NeverUsed: Story = { ...story("never-used"), name: "Never used" };
export const LongName: Story = { ...story("long-name"), name: "Long name" };
export const LongNamePhone: Story = {
  ...story("long-name", true),
  name: "Long name on a phone",
};

export const NewToken: Story = { ...story("new-token"), name: "New token" };
export const NewTokenPhone: Story = {
  ...story("new-token", true),
  name: "New token on a phone",
};

export const Proof: Story = { ...story("proof"), name: "Password step" };
export const ProofPhone: Story = {
  ...story("proof", true),
  name: "Password step on a phone",
};
export const ProofError: Story = {
  ...story("proof-error"),
  name: "Password step error",
};

export const ShownOnce: Story = { ...story("shown-once"), name: "Shown once" };
export const ShownOncePhone: Story = {
  ...story("shown-once", true),
  name: "Shown once on a phone",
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

export const SignOut: Story = {
  ...story("sign-out"),
  name: "Sign out a terminal",
};
export const SignOutPhone: Story = {
  ...story("sign-out", true),
  name: "Sign out a terminal on a phone",
};

export const Waiting: Story = { ...story("waiting"), name: "Waiting token" };
export const WaitingPhone: Story = {
  ...story("waiting", true),
  name: "Waiting token on a phone",
};

export const Held: Story = { ...story("held"), name: "Held token" };
export const HeldPhone: Story = {
  ...story("held", true),
  name: "Held token on a phone",
};

export const Stopped: Story = { ...story("stopped"), name: "Stopped token" };
export const StoppedPhone: Story = {
  ...story("stopped", true),
  name: "Stopped token on a phone",
};

export const OrgViewer: Story = {
  ...story("org-viewer"),
  name: "Read-only organization",
};
export const SpaceViewer: Story = {
  ...story("space-viewer"),
  name: "Viewer in a space",
};

export const Refused: Story = { ...story("refused"), name: "Creation refused" };
export const Busy: Story = { ...story("busy"), name: "Creating token" };

export const Loading: Story = { ...story("loading"), name: "Loading" };
export const Offline: Story = { ...story("offline"), name: "Offline" };
export const NotFound: Story = { ...story("not-found"), name: "Not found" };
export const NoAccess: Story = { ...story("no-access"), name: "No access" };
export const WorstCase: Story = { ...story("worst-case"), name: "Worst case" };
export const Phone: Story = { ...story("phone", true), name: "Phone" };

export const OnceTokenCopyRefused: Story = {
  ...ShownOnce,
  name: "One-time token copy refused",
  beforeEach: refuseClipboard,
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    const receipt = await page.findByRole("dialog", {
      name: "Copy your token now",
    });
    const dialog = within(receipt);
    const value = receipt.querySelector("code")?.textContent;
    await expect(value).toBeTruthy();
    const copy = dialog.getByRole("button", { name: "Copy token" });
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
        page.queryByRole("dialog", { name: "Copy your token now" }),
      ).toBeNull();
    });
  },
};
