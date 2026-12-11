import type { Meta, StoryObj } from "@storybook/react-vite";
import { OAuthButton, OAuthButtons } from "./oauth-buttons";
import { sampleProviders } from "./oauth-buttons.examples";

const meta = {
  title: "Blocks/Auth/OAuthButtons",
  component: OAuthButtons,
  tags: ["autodocs"],
  decorators: [
    (Story) => (
      <div
        style={{ maxWidth: "var(--auth-panel-width)", marginInline: "auto" }}
      >
        <Story />
      </div>
    ),
  ],
} satisfies Meta<typeof OAuthButtons>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {
  args: {
    children: sampleProviders.map((provider) => (
      <OAuthButton key={provider.id} provider={provider}>
        {`Continue with ${provider.name}`}
      </OAuthButton>
    )),
  },
};

export const Loading: Story = {
  args: {
    children: sampleProviders.map((provider) => (
      <OAuthButton
        key={provider.id}
        provider={provider}
        loading={provider.id === "github"}
      >
        {`Continue with ${provider.name}`}
      </OAuthButton>
    )),
  },
};

export const Disabled: Story = {
  args: {
    children: sampleProviders.map((provider) => (
      <OAuthButton key={provider.id} provider={provider} disabled>
        {`Continue with ${provider.name}`}
      </OAuthButton>
    )),
  },
};

export const LongContent: Story = {
  args: Default.args,
  decorators: [
    (Story) => (
      <div style={{ maxInlineSize: "280px", marginInline: "auto" }}>
        <Story />
      </div>
    ),
  ],
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { viewport: { defaultViewport: "phone" } },
};

export const WithoutALogo: Story = {
  name: "A provider without a logo",
  args: {
    children: [
      ...sampleProviders,
      { id: "example", name: "Example Sign-On" },
      {
        id: "example-regional",
        name: "Example Foundation for Regional Research Single Sign-On",
      },
    ].map((provider) => (
      <OAuthButton key={provider.id} provider={provider}>
        {`Continue with ${provider.name}`}
      </OAuthButton>
    )),
  },
};
