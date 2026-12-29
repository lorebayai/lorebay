import {
  AccountStoryPhone,
  DeletedStory,
} from "../../../../sample/account-story";
import type { Meta, StoryObj } from "@storybook/react-vite";

const meta = {
  title: "Account/Accounts/Sign in/Account deleted",
  component: DeletedStory,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof DeletedStory>;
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

export const Default: Story = { ...story("default"), name: "Account deleted" };
export const DefaultPhone: Story = {
  ...story("default", true),
  name: "Account deleted on a phone",
};

export const ManyOrganizations: Story = {
  ...story("many-orgs"),
  name: "Account deleted with several organizations",
};
export const NoOrganizations: Story = {
  ...story("no-orgs"),
  name: "Account deleted with no organizations",
};

export const OtherBrowser: Story = {
  ...story("other-browser"),
  name: "In another browser",
};
export const OtherBrowserPhone: Story = {
  ...story("other-browser", true),
  name: "In another browser on a phone",
};

export const Continued: Story = {
  ...story("continued"),
  name: "Signed out of this browser",
};
export const ContinuedPhone: Story = {
  ...story("continued", true),
  name: "Signed out of this browser on a phone",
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

export const NoLanguage: Story = {
  ...story("no-language"),
  name: "Single language",
};

export const WorstCase: Story = { ...story("worst-case"), name: "Worst case" };
export const WorstCasePhone: Story = {
  ...story("worst-case", true),
  name: "Worst case on a phone",
};

export const Phone: Story = { ...story("phone", true), name: "Phone" };
