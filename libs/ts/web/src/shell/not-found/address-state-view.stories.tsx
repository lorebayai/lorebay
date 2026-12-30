import type { Meta, StoryObj } from "@storybook/react-vite";
import { world } from "@lorebay/ui/story-data";
import { expect, within } from "storybook/test";
import { trackClipboardRefusal } from "../../sample/story-clipboard";
import { sampleBases, waysInAddresses } from "../../sample/ways-in";
import { AddressStateView } from "./address-state-view";
import {
  AddressStory,
  type AddressState,
} from "../../sample/ways-in-address-story";

const meta = {
  title: "Shell/Not found",
  component: AddressStory,
  parameters: { layout: "fullscreen" },
  args: { state: "unknown" },
} satisfies Meta<typeof AddressStory>;

export default meta;
type Story = StoryObj<typeof meta>;

function story(state: AddressState, phone = false): Story {
  return {
    args: { state },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}

export const Unknown: Story = { ...story("unknown"), name: "In the app" };
export const UnknownPhone: Story = {
  ...story("unknown", true),
  name: "In the app on a phone",
};

export const NoAccess: Story = {
  ...story("no-access"),
  name: "No access",
};
export const NoAccessPhone: Story = {
  ...story("no-access", true),
  name: "No access on a phone",
};

export const Outside: Story = { ...story("outside"), name: "Outside the app" };
export const OutsidePhone: Story = {
  ...story("outside", true),
  name: "Outside the app on a phone",
};

export const SignedOut: Story = {
  ...story("signed-out"),
  name: "Signed out",
};
export const SignedOutPhone: Story = {
  ...story("signed-out", true),
  name: "Signed out on a phone",
};

export const TaskShortLink: Story = {
  ...story("task-signed-out"),
  name: "Task short link while signed out",
};
export const TaskShortLinkPhone: Story = {
  ...story("task-signed-out", true),
  name: "Task short link while signed out on a phone",
};

export const Moved: Story = { ...story("moved"), name: "Moved" };
export const MovedPhone: Story = {
  ...story("moved", true),
  name: "Moved on a phone",
};

export const RemovedSpace: Story = {
  ...story("removed-space"),
  name: "Removed from a space",
};
export const RemovedSpacePhone: Story = {
  ...story("removed-space", true),
  name: "Removed from a space on a phone",
};

export const Removed: Story = { ...story("removed"), name: "Removed" };
export const RemovedPhone: Story = {
  ...story("removed", true),
  name: "Removed on a phone",
};

export const Version: Story = {
  ...story("version"),
  name: "Version not kept",
};
export const VersionPhone: Story = {
  ...story("version", true),
  name: "Version not kept on a phone",
};

export const Error: Story = { ...story("error"), name: "Server error" };
export const ErrorPhone: Story = {
  ...story("error", true),
  name: "Server error on a phone",
};

export const PseudoLocale: Story = {
  name: "Pseudo-locale",
  globals: { locale: "en-XA" },
  render: () => <AddressStateView state="error" onRetry={() => undefined} />,
};

export const Offline: Story = { ...story("offline"), name: "Offline" };
export const OfflinePhone: Story = {
  ...story("offline", true),
  name: "Offline on a phone",
};

export const Loading: Story = { ...story("loading"), name: "Loading" };
export const LoadingPhone: Story = {
  ...story("loading", true),
  name: "Loading on a phone",
};

export const WorstCase: Story = { ...story("worst-case"), name: "Worst case" };
export const WorstCasePhone: Story = {
  ...story("worst-case", true),
  name: "WorstCase on a phone",
};

function shareCopyRefused(state: "moved" | "removed" | "version"): Story {
  const { beforeEach, writes } = trackClipboardRefusal();
  const removed = state === "removed";
  return {
    ...story(state, removed),
    beforeEach,
    play: async ({ canvasElement, userEvent }) => {
      const page = within(canvasElement.ownerDocument.body);
      if (removed) {
        await userEvent.click(
          await page.findByRole("button", { name: "Copy link" }),
        );
      } else {
        await userEvent.click(
          await page.findByRole("button", {
            name: "More for \u2068Refund policy\u2069",
          }),
        );
        await userEvent.click(
          await page.findByRole("menuitem", { name: "Copy link" }),
        );
      }
      const dialog = within(
        await page.findByRole("dialog", { name: "Copy this text" }),
      );
      const address = new URL(waysInAddresses.link, sampleBases.web).href;
      await expect(dialog.getByLabelText("Text to copy")).toHaveTextContent(
        address,
      );
      await expect(page.queryByText("Link copied.")).toBeNull();
      await expect(writes).toEqual([address]);
    },
  };
}

export const MovedShareCopyRefused: Story = {
  ...shareCopyRefused("moved"),
  name: "Moved entry share link copy refused",
};
export const RemovedShareCopyRefused: Story = {
  ...shareCopyRefused("removed"),
  name: "Removed entry share link copy refused on a phone",
};
export const VersionShareCopyRefused: Story = {
  ...shareCopyRefused("version"),
  name: "Version not kept share link copy refused",
};

export const DecisionOtherAccount: Story = {
  name: "Decision link as another account",
  render: () => (
    <AddressStateView
      state="other-account"
      outside="decision"
      email={world.me.email}
      changeAccountHref={sampleBases.web}
      homeHref={sampleBases.web}
    />
  ),
};

export const DecisionOtherAccountPhone: Story = {
  ...DecisionOtherAccount,
  name: "Decision link as another account on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const DecisionOtherAccountSent: Story = {
  name: "Decision link as another account after send",
  render: () => (
    <AddressStateView
      state="other-account"
      outside="decision"
      email={world.me.email}
      note="You signed in as someone else. Check this request for your approval."
      changeAccountHref={sampleBases.web}
      homeHref={sampleBases.web}
    />
  ),
};

export const DecisionOtherAccountSentPhone: Story = {
  ...DecisionOtherAccountSent,
  name: "Decision link as another account after send on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};
