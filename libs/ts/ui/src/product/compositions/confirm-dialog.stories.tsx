import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { within } from "storybook/test";
import {
  ConfirmDialog,
  type ConfirmDialogProps,
} from "../../patterns/confirm-dialog";
import {
  eraseVersion,
  ReasonStory,
} from "../../patterns/confirm-dialog/confirm-dialog.examples";
import { Button } from "../../primitives/button";
import { CopyButton } from "../../primitives/copy-button";
import { ManualCopy } from "../shared/manual-copy";
import manualCopyStyles from "./manual-copy-stories.module.css";
import { world } from "../story-data/world";
import { StatusLabel } from "../shared/status-label";
import { Tombstone } from "../shared/tombstone";

const meta = {
  title: "Product/Compositions/ConfirmDialog",
  component: ConfirmDialog,
  args: eraseVersion,
} satisfies Meta<typeof ConfirmDialog>;

export default meta;
type Story = StoryObj<typeof meta>;

export const ErasedVersion: Story = {
  render: (args) => (
    <ReasonStory
      args={args}
      initialValue={{ selectedId: "old-draft", text: "" }}
      status={<StatusLabel object="knowledge" state="to-review" />}
      historyLabel="Refund policy › History, after the dialog"
      renderErasedVersion={(reason) => (
        <Tombstone
          subject="v2"
          actor="Elena"
          date={{ label: "Nov 21", dateTime: "2026-11-21" }}
          reason={reason}
        />
      )}
    />
  ),
  play: async ({ canvasElement, userEvent }) => {
    const dialog = await within(canvasElement.ownerDocument.body).findByRole(
      "alertdialog",
    );
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Erase v2 for good" }),
    );
  },
};

const exampleAgent = world.agents.find(({ id }) => id === "lark");
if (!exampleAgent) throw new Error("The confirmation requires a sample agent.");
const agentName = exampleAgent.name;

function CopyStopPrompt({ phone }: { phone: boolean }) {
  const [failed, setFailed] = useState(false);
  const prompt = `Stop your work in ${world.org.name}.`;
  return (
    <>
      <CopyButton
        label="Copy a stop prompt"
        text={prompt}
        size={phone ? "touch" : "md"}
        persistFailure
        failureAnnouncement="Couldn't copy. The prompt is selected for copying by hand."
        onClick={() => {
          setFailed(false);
        }}
        onResult={(result) => {
          setFailed(result === "failed");
        }}
      />
      {failed && (
        <ManualCopy
          className={manualCopyStyles.manualCopy}
          value={prompt}
          label="Stop prompt to copy by hand"
        />
      )}
    </>
  );
}

function countedEffects(phone: boolean): ConfirmDialogProps {
  return {
    defaultOpen: true,
    trigger: <Button>Review disconnect</Button>,
    variant: "counted-effects",
    presentation: phone ? "sheet" : "dialog",
    title: `Disconnect ${agentName} from ${world.org.name}?`,
    description: undefined,
    confirmLabel: `Disconnect ${agentName}`,
    cancelLabel: `Keep ${agentName}`,
    tone: "danger",
    sections: [
      {
        heading: "Access",
        content: (
          <>
            <p>
              {agentName} loses access to {world.org.name}.
            </p>
            <CopyStopPrompt phone={phone} />
          </>
        ),
      },
      {
        heading: "What stops",
        rows: [
          ["Planned tasks returned for other agents", "1: T-68"],
          ["Requests withdrawn", "1"],
        ],
      },
      {
        heading: "What stays",
        content: <p>{agentName}’s records keep their agent and sponsor.</p>,
      },
    ],
  };
}

export const CountedEffects: Story = {
  render: () => <ConfirmDialog {...countedEffects(false)} />,
};

export const CountedEffectsOnPhone: Story = {
  render: () => <ConfirmDialog {...countedEffects(true)} />,
  globals: { viewport: { value: "phone", isRotated: false } },
};
