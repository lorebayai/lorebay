import { expect } from "storybook/test";
import {
  AccountStoryPhone,
  AppearanceStory,
} from "../../../../sample/account-story";
import type { Meta, StoryObj } from "@storybook/react-vite";

const meta = {
  title: "Account/Accounts/Appearance",
  component: AppearanceStory,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof AppearanceStory>;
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
  name: "Settings, Appearance",
};
export const LanguageAndTheme: Story = {
  ...story("language"),
  name: "Settings, Appearance with Language and Theme",
};

export const LanguageWithoutTheme: Story = {
  ...story("language-only"),
  name: "Settings, Appearance with Language",
};

export const DefaultPhone: Story = {
  ...story("default", true),
  name: "Settings, Appearance on a phone",
};

export const Dark: Story = { ...story("dark"), name: "Dark" };
export const DarkPhone: Story = {
  ...story("dark", true),
  name: "Dark on a phone",
};

export const Light: Story = { ...story("light"), name: "Light" };
export const LightPhone: Story = {
  ...story("light", true),
  name: "Light on a phone",
};

export const LessMotion: Story = {
  ...story("less-motion"),
  name: "Less motion",
};
export const LessMotionPhone: Story = {
  ...story("less-motion", true),
  name: "Less motion on a phone",
};

export const LargerText: Story = {
  ...story("larger-text"),
  name: "Larger text",
};
export const LargerTextPhone: Story = {
  ...story("larger-text", true),
  name: "Larger text on a phone",
};

export const UnderlinedLinks: Story = {
  ...story("underlined-links"),
  name: "Always underline links",
};
export const UnderlinedLinksPhone: Story = {
  ...story("underlined-links", true),
  name: "Always underline links on a phone",
};

export const RefusedSave: Story = {
  ...story("refused-save"),
  name: "Couldn’t save",
};
export const RefusedSavePhone: Story = {
  ...story("refused-save", true),
  name: "Couldn’t save on a phone",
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

export const SaveAppearance: Story = {
  ...Default,
  name: "Save an appearance preference",
  play: async ({ canvas, userEvent }) => {
    const dark = canvas.getByRole("radio", { name: "Dark" });
    await userEvent.click(dark);
    await expect(dark).toBeChecked();
    await expect(await canvas.findByText("Appearance saved.")).toBeVisible();
  },
};

export const RetryAppearanceSave: Story = {
  ...RefusedSave,
  name: "Retry an appearance save",
  play: async ({ canvas, userEvent }) => {
    const dark = canvas.getByRole("radio", { name: "Dark" });
    await userEvent.click(dark);
    await expect(dark).not.toBeChecked();
    await userEvent.click(canvas.getByRole("button", { name: "Try again" }));
    await expect(dark).toBeChecked();
    await expect(await canvas.findByText("Appearance saved.")).toBeVisible();
  },
};
