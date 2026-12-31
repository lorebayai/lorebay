import { world } from "@lorebay/ui/story-data";
import { useState } from "react";
import { action } from "storybook/actions";
import { expect } from "storybook/test";
import {
  CliNotSignedInView,
  CliSignInView,
  CliSignedInView,
} from "./cli-sign-in-view";
import {
  waysInCliCode,
  waysInCliNamespaces,
  waysInFixture,
} from "../../../../sample/ways-in";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { type WaysInState } from "../../../../sample/ways-in";
import { renderWaysInHandoff } from "../../../../sample/ways-in-handoff";
import { WaysInStory } from "../../../../sample/ways-in-story";

const meta = {
  title: "Account/Accounts/CLI code page",
  component: WaysInStory,
  parameters: { layout: "fullscreen" },
  args: { state: "sign-in:cli", renderHandoff: renderWaysInHandoff },
} satisfies Meta<typeof WaysInStory>;
export default meta;
type Story = StoryObj<typeof meta>;

function story(
  state: Extract<WaysInState, `sign-in:${string}`>,
  phone = false,
): Story {
  return {
    args: { state },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}

export const Cli = { ...story("sign-in:cli"), name: "Pick the namespace" };
export const CliStep: Story = {
  ...story("sign-in:cli-step"),
  name: "Confirm the CLI command",
};
export const CliStepPhone: Story = {
  ...story("sign-in:cli-step", true),
  name: "Confirm the CLI command on a phone",
};
export const CliPhone: Story = {
  ...story("sign-in:cli", true),
  name: "The CLI and its code on a phone",
};
export const CliAuth: Story = {
  ...story("sign-in:cli-auth"),
  name: "Sign in from the CLI",
};
export const CliAuthPhone: Story = {
  ...story("sign-in:cli-auth", true),
  name: "Sign in from the CLI on a phone",
};
export const CliCode = { ...story("sign-in:cli-code"), name: "Type the code" };
export const CliCodePhone: Story = {
  ...story("sign-in:cli-code", true),
  name: "The CLI, code typed here on a phone",
};
export const CliCodeSignedOut: Story = {
  ...story("sign-in:cli-code-signed-out"),
  name: "The CLI, code typed in a signed-out browser",
};
export const CliCodeSignedOutPhone: Story = {
  ...story("sign-in:cli-code-signed-out", true),
  name: "The CLI, code typed in a signed-out browser on a phone",
};
export const CliCodeError = {
  ...story("sign-in:cli-code-error"),
  name: "The code lapsed or doesn't match",
};
export const CliCodeErrorPhone: Story = {
  ...story("sign-in:cli-code-error", true),
  name: "The CLI · enter the code on a phone",
};
export const CliElsewhere: Story = {
  ...story("sign-in:cli-elsewhere"),
  name: "The CLI, another computer",
};
export const CliElsewherePhone: Story = {
  ...story("sign-in:cli-elsewhere", true),
  name: "The CLI, another computer on a phone",
};
export const CliLapsed: Story = {
  ...story("sign-in:cli-lapsed"),
  name: "The CLI, code lapsed",
};
export const CliLapsedPhone: Story = {
  ...story("sign-in:cli-lapsed", true),
  name: "The CLI, code lapsed on a phone",
};
export const CliDone: Story = {
  ...story("sign-in:cli-done"),
  name: "The CLI is signed in",
};
export const CliDonePhone: Story = {
  ...story("sign-in:cli-done", true),
  name: "The CLI is signed in on a phone",
};
export const CliOffline: Story = {
  ...story("sign-in:cli-offline"),
  name: "The CLI · offline",
};
export const CliOfflinePhone: Story = {
  ...story("sign-in:cli-offline", true),
  name: "The CLI · offline on a phone",
};
export const CliSlow: Story = {
  ...story("sign-in:cli-slow"),
  name: "The CLI · slow",
};
export const CliSlowPhone: Story = {
  ...story("sign-in:cli-slow", true),
  name: "The CLI · slow on a phone",
};
export const CliLoading: Story = {
  ...story("sign-in:cli-loading"),
  name: "The CLI · loading",
};
export const CliLoadingPhone: Story = {
  ...story("sign-in:cli-loading", true),
  name: "The CLI · loading on a phone",
};
export const CliWorstCase: Story = {
  ...story("sign-in:cli-worst-case"),
  name: "The CLI · WorstCase",
};
export const CliWorstCasePhone: Story = {
  ...story("sign-in:cli-worst-case", true),
  name: "The CLI · WorstCase on a phone",
};

function SingleNamespaceCli() {
  const [signedIn, setSignedIn] = useState(false);
  const namespace = {
    id: world.org.id,
    name: world.org.name,
    address: `lorebay.example.com/${world.org.slug}`,
  };
  const fixture = waysInFixture.demo;
  if (signedIn) return <CliSignedInView device={fixture.device} />;
  return (
    <CliSignInView
      code={waysInCliCode}
      device={fixture.device}
      email={fixture.email}
      expires="14:35 UTC"
      namespace={namespace.id}
      namespaces={[namespace]}
      onNamespaceChange={action("Choose namespace")}
      onConfirm={() => {
        setSignedIn(true);
      }}
      onCancel={action("Cancel CLI sign-in")}
    />
  );
}

export const CliSingle: Story = {
  name: "Single organization CLI sign-in",
  render: () => <SingleNamespaceCli />,
};

export const CliSinglePhone: Story = {
  ...CliSingle,
  name: "Single organization CLI sign-in on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ConfirmTheCliSignIn: Story = {
  name: "Confirm the CLI sign-in",
  render: () => <SingleNamespaceCli />,
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Confirm" }));
    await expect(await canvas.findByText(/Confirmed for/)).toBeVisible();
  },
};

export const CliFreshSignInConfirmed: Story = {
  name: "Fresh CLI sign-in confirmed",
  render: () => (
    <CliSignedInView device={waysInFixture.demo.device} freshSignIn />
  ),
};

export const CliWithoutScript: Story = {
  name: "Pick the namespace without script",
  render: () => (
    <CliSignInView
      code={waysInCliCode}
      device={waysInFixture.demo.device}
      namespace="org"
      namespaces={waysInCliNamespaces(waysInFixture.demo)}
      native
      controls={{ action: action("Submit") }}
      onNamespaceChange={action("Choose namespace")}
      onConfirm={action("Confirm")}
      onCancel={action("Cancel CLI sign-in")}
    />
  ),
};
export const CliWithoutScriptPhone: Story = {
  ...CliWithoutScript,
  name: "Pick the namespace without script on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CliDeclined: Story = {
  name: "The CLI sign-in was canceled",
  render: () => <CliNotSignedInView />,
};
export const CliDeclinedPhone: Story = {
  ...CliDeclined,
  name: "The CLI sign-in was canceled on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};
