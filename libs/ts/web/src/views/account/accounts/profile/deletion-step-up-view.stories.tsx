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
  worstProfile,
} from "../../../../sample/profile";
import { sampleBases } from "../../../../sample/ways-in";
import { DeletionStepUpView } from "./deletion-step-up-view";

function DeletionStory({
  state = "preview",
  size,
  terminal = "named",
}: {
  size?: Parameters<typeof deletionSample>[2];
  terminal?: "named" | "unnamed" | "long";
  state?:
    | "preview"
    | "mismatch"
    | "refusal"
    | "interrupted"
    | "working"
    | "read-failed";
}) {
  const t = useTranslations();
  const [error, setError] = useState(
    state === "mismatch"
      ? deletionStepUpSample.mismatch
      : state === "interrupted"
        ? t("web.account.profile.delete.freshSignInInterrupted")
        : undefined,
  );
  const [deleting, setDeleting] = useState(false);
  const [retried, setRetried] = useState(false);
  const readFailed = state === "read-failed" && !retried;
  const account = size === "large-counts" ? worstProfile : profileAccount;
  return (
    <DeletionStepUpView
      deletion={readFailed ? undefined : deletionSample(account, false, size)}
      account={account}
      deleting={deleting}
      terminalName={
        terminal === "long"
          ? deletionStepUpSample.longTerminalName
          : terminal === "named"
            ? deletionStepUpSample.terminalName
            : undefined
      }
      webBase={sampleBases.web}
      exportHref={profileExportHref()}
      error={readFailed ? t("web.account.profile.delete.previewFailed") : error}
      onRetry={
        readFailed
          ? () => {
              setRetried(true);
            }
          : undefined
      }
      deletionRefusal={
        state === "refusal" ? deletionRefusalSample.sentence : undefined
      }
      deletionRefusalOrgs={
        state === "refusal" ? deletionRefusalSample.orgs : undefined
      }
      onDelete={() => {
        if (state === "working") setDeleting(true);
        else setError(deletionStepUpSample.mismatch);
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
export const DeleteFromCliReadFailed: Story = {
  name: "CLI deletion, preview could not be read",
  args: { state: "read-failed", size: "large" },
};
export const DeleteFromCliReadRecovered: Story = {
  ...DeleteFromCliReadFailed,
  name: "CLI deletion, preview recovered after retry",
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(
      await canvas.findByRole("button", { name: "Try again" }),
    );
    await expect(
      await canvas.findByRole("textbox", { name: /^Type /u }),
    ).toHaveFocus();
  },
};
export const DeleteFromCliEmpty: Story = {
  name: "Delete from the CLI with no losses",
  args: { size: "empty" },
};
export const DeleteFromCliLargeCounts: Story = {
  name: "Delete from the CLI with a large count and long email",
  args: { size: "large-counts", terminal: "long" },
};
export const DeleteFromCliWorking: Story = {
  name: "CLI account deletion in progress",
  args: { state: "working", size: "large" },
  play: async ({ canvas, userEvent }) => {
    await userEvent.type(
      await canvas.findByRole("textbox", { name: /^Type /u }),
      profileAccount.email,
    );
    await userEvent.click(
      canvas.getByRole("button", { name: "Delete account" }),
    );
    await expect(
      canvas.getByRole("button", { name: "Deleting your account…" }),
    ).toHaveAttribute("aria-busy", "true");
  },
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
