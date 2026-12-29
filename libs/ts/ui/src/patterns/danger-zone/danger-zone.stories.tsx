import type { Meta, StoryObj } from "@storybook/react-vite";
import { useRef, useState } from "react";
import { Button } from "../../primitives/button";
import { SettingsRow } from "../settings-row";
import {
  DangerZone,
  DangerZoneBlocked,
  DangerZoneConfirmation,
  DangerZoneConsequences,
  DangerZonePhoneConfirmation,
  DangerZoneTypedConfirmation,
} from ".";

const meta = {
  title: "Patterns/DangerZone",
  component: DangerZone,
  args: { title: "Danger zone", children: null },
} satisfies Meta<typeof DangerZone>;

export default meta;
type Story = StoryObj<typeof meta>;

export const QuietRows: Story = {
  render: () => (
    <DangerZone title="Danger zone">
      <SettingsRow
        label="Leave Rowanfield"
        value={
          <DangerZoneBlocked>
            The server's configuration names you an admin. Change it there
            first.
          </DangerZoneBlocked>
        }
      />
      <SettingsRow
        label="Export"
        value="Current Knowledge, tasks, requests and files"
        action={<Button>Export…</Button>}
      />
    </DangerZone>
  ),
};

export const Consequences: Story = {
  render: () => (
    <DangerZoneConfirmation
      targetId="rowanfield"
      trigger={<Button>Leave org…</Button>}
      title="Leave Rowanfield?"
      description="Admin · joined Mar 3"
      confirmLabel="Leave org"
      cancelLabel="Stay in Rowanfield"
      pendingLabel="Leaving"
      onConfirm={() => undefined}
      defaultOpen
    >
      <DangerZoneConsequences
        rows={[
          {
            id: "next",
            label: "Then",
            content:
              "Your spaces stay with their members. Your agents leave with you.",
          },
        ]}
      />
    </DangerZoneConfirmation>
  ),
};

function TypedStory({ failOnce = false }: { failOnce?: boolean }) {
  const [message, setMessage] = useState("");
  const shouldFail = useRef(failOnce);
  return (
    <>
      <DangerZoneTypedConfirmation
        targetId="rowanfield"
        trigger={<Button>Delete…</Button>}
        title="Delete Rowanfield for good?"
        description="This happens now and cannot be undone."
        confirmLabel="Delete Rowanfield and its data"
        cancelLabel="Keep Rowanfield"
        confirmationText="rowanfield"
        pendingLabel="Deleting"
        defaultOpen
        onConfirm={async () => {
          if (shouldFail.current) {
            shouldFail.current = false;
            await new Promise((resolve) => setTimeout(resolve, 400));
            throw new Error("Delete temporarily unavailable");
          }
          setMessage("Rowanfield is deleted.");
        }}
        errorMessage="Rowanfield couldn't be deleted. Try again."
      >
        <DangerZoneConsequences
          rows={[
            { id: "goes", label: "Goes", content: "4 spaces and 412 files" },
            {
              id: "stays",
              label: "Stays",
              content: "The audit record, 400 days",
            },
          ]}
        />
      </DangerZoneTypedConfirmation>
      <p role="status">{message}</p>
    </>
  );
}

export const TypedConfirmation: Story = { render: () => <TypedStory /> };
export const RetryAfterFailure: Story = {
  render: () => <TypedStory failOnce />,
};

export const OpenOnPhone: Story = {
  globals: { viewport: { value: "phone" } },
  render: () => (
    <DangerZonePhoneConfirmation
      targetId="pinecrest"
      trigger={<Button>Leave…</Button>}
      title="Leave Pinecrest?"
      description="You lose access to Pinecrest now. What you made there stays, shown as a former member's."
      confirmLabel="Leave Pinecrest"
      cancelLabel="Stay in Pinecrest"
      pendingLabel="Leaving"
      defaultOpen
      onConfirm={() => undefined}
    >
      <p>To come back, someone in Pinecrest has to add you again.</p>
    </DangerZonePhoneConfirmation>
  ),
};
