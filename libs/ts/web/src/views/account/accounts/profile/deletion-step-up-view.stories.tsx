import { useTranslations } from "#translator";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { expect } from "storybook/test";
import {
  deletionRefusalSample,
  deletionSample,
  deletionStepUpSample,
  profileAccount,
  profileExportHref,
} from "../../../../sample/profile";
import { sampleBases } from "../../../../sample/ways-in";
import { DeletionStepUpView } from "./deletion-step-up-view";

function DeletionStory({
  state = "preview",
  size,
  terminal = "named",
}: {
  size?: "small" | "large";
  terminal?: "named" | "unnamed" | "long";
  state?: "preview" | "mismatch" | "refusal" | "interrupted";
}) {
  const t = useTranslations();
  const [error, setError] = useState(
    state === "mismatch"
      ? deletionStepUpSample.mismatch
      : state === "interrupted"
        ? t("web.account.profile.delete.freshSignInInterrupted")
        : undefined,
  );
  return (
    <DeletionStepUpView
      deletion={deletionSample(profileAccount, false, size)}
      account={profileAccount}
      terminalName={
        terminal === "long"
          ? deletionStepUpSample.longTerminalName
          : terminal === "named"
            ? deletionStepUpSample.terminalName
            : undefined
      }
      webBase={sampleBases.web}
      exportHref={profileExportHref()}
      error={error}
      deletionRefusal={
        state === "refusal" ? deletionRefusalSample.sentence : undefined
      }
      deletionRefusalOrgs={
        state === "refusal" ? deletionRefusalSample.orgs : undefined
      }
      onDelete={() => {
        setError(deletionStepUpSample.mismatch);
      }}
    />
  );
}
const meta = {
  title: "Account/Accounts/Profile",
  component: DeletionStory,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof DeletionStory>;
export default meta;
type Story = StoryObj<typeof meta>;
const phone = { viewport: { value: "phone", isRotated: false } };
export const DeleteFromCli: Story = {
  name: "Delete your account from the CLI",
  args: { state: "preview", size: "large" },
  tags: ["rtl"],
};
export const DeleteFromCliPhone: Story = {
  ...DeleteFromCli,
  name: "Delete your account from the CLI on a phone",
  globals: phone,
};
export const DeleteFromCliSmall: Story = {
  name: "CLI deletion with one agent",
  args: { size: "small" },
};
export const DeleteFromCliSmallPhone: Story = {
  ...DeleteFromCliSmall,
  name: "CLI deletion with one agent on a phone",
  globals: phone,
};
export const DeleteFromCliLarge: Story = {
  name: "CLI deletion with many effects",
  args: { size: "large" },
  play: async ({ canvas, canvasElement }) => {
    const viewport = canvasElement.ownerDocument.documentElement.clientHeight;
    for (const action of [
      canvas.getByRole("link", { name: "Cancel" }),
      canvas.getByRole("button", { name: "Type your email first" }),
    ]) {
      await expect(action.getBoundingClientRect().bottom).toBeLessThanOrEqual(
        viewport,
      );
    }
  },
};
export const DeleteFromCliLargePhone: Story = {
  ...DeleteFromCliLarge,
  name: "CLI deletion with many effects on a phone",
  globals: phone,
};
export const DeleteFromCliMismatch: Story = {
  name: "CLI deletion, typed mismatch",
  args: { state: "mismatch" },
};
export const DeleteFromCliMismatchPhone: Story = {
  ...DeleteFromCliMismatch,
  name: "CLI deletion, typed mismatch on a phone",
  globals: phone,
};
export const DeleteFromCliRefusal: Story = {
  name: "CLI deletion, held back by the server's rule",
  args: { state: "refusal" },
};
export const DeleteFromCliRefusalPhone: Story = {
  ...DeleteFromCliRefusal,
  name: "CLI deletion, held back by the server's rule on a phone",
  globals: phone,
};
export const DeleteFromCliInterrupted: Story = {
  name: "CLI deletion, fresh sign-in interrupted",
  args: { state: "interrupted" },
};
export const DeleteFromCliInterruptedPhone: Story = {
  ...DeleteFromCliInterrupted,
  name: "CLI deletion, fresh sign-in interrupted on a phone",
  globals: phone,
};

export const DeleteFromUnnamedCli: Story = {
  ...DeleteFromCli,
  name: "Delete your account from an unnamed terminal",
  args: { ...DeleteFromCli.args, terminal: "unnamed" },
};

export const DeleteFromLongNamedCli: Story = {
  ...DeleteFromCli,
  name: "Delete your account from a terminal with a long name",
  args: { ...DeleteFromCli.args, terminal: "long" },
};
