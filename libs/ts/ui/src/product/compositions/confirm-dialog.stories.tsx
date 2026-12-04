import { policyErasure, policyVersions } from "../story-data/history-examples";
import { refundEntries } from "../story-data/work-examples";
import { larkDeparture } from "../story-data/work-examples";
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
      args={{
        ...args,
        title: `Erase v${String(policyErasure.version)} of ${refundEntries.policy.title} for good?`,
        confirmLabel: `Erase v${String(policyErasure.version)} for good`,
        cancelLabel: `Keep v${String(policyErasure.version)}`,
      }}
      record={refundEntries.policy}
      initialValue={{ selectedId: "old-draft", text: "" }}
      status={<StatusLabel object="knowledge" state="to-review" />}
      historyLabel={`${refundEntries.policy.title} › History, after the dialog`}
      renderHistory={(reason) => (
        <div role="status">
          {policyVersions
            .filter(({ version }) => version <= 3)
            .map((item) =>
              item.version === policyErasure.version && reason ? (
                <Tombstone
                  key={item.version}
                  subject={`v${String(item.version)}`}
                  actor={policyErasure.actor}
                  date={policyErasure.date}
                  reason={reason}
                />
              ) : (
                <p key={item.version}>
                  <b>v{item.version}</b> ·{" "}
                  {item.version === policyErasure.version
                    ? policyErasure.originalDay
                    : item.day}{" "}
                  · written by{" "}
                  {item.version === policyErasure.version
                    ? policyErasure.originalAuthor
                    : item.author}
                </p>
              ),
            )}
        </div>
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

const exampleAgent = world.agents.find(
  ({ id }) => id === larkDeparture.agentId,
);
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
          [
            "Planned tasks returned for other agents",
            `1: ${larkDeparture.returnedTask}`,
          ],
          ["Requests withdrawn", String(larkDeparture.requestsWithdrawn)],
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
