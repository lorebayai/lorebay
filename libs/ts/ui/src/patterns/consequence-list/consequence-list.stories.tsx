import type { Meta, StoryObj } from "@storybook/react-vite";
import { ConsequenceList } from ".";
import {
  rowanfieldDeletionCounts,
  rowanfieldRetainedRecords,
  ConsequenceExampleFrame,
  ConsequenceNumber as Number,
  MemberRemovalExample,
  memberRemovalRequests,
} from "./consequence-list.examples";

const meta = {
  title: "Patterns/ConsequenceList",
  parameters: { layout: "centered" },
  decorators: [
    (Story, { parameters }) => (
      <ConsequenceExampleFrame dialog={parameters.dialogFrame === true}>
        <Story />
      </ConsequenceExampleFrame>
    ),
  ],
} satisfies Meta<typeof ConsequenceList>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Grouped: Story = {
  render: () => <MemberRemovalExample requests={memberRemovalRequests} />,
};

export const Counts: Story = {
  render: () => (
    <ConsequenceList
      variant="counts"
      summary="All of this goes with Rowanfield, for good."
      items={rowanfieldDeletionCounts}
    />
  ),
};

export const CountsWithRetainedRecords: Story = {
  parameters: { dialogFrame: true },
  render: () => (
    <ConsequenceList
      variant="counts"
      label="Goes"
      items={rowanfieldDeletionCounts}
      rows={rowanfieldRetainedRecords}
    />
  ),
};

export const LongContentOnPhone: Story = {
  parameters: { layout: "fullscreen" },
  render: () => (
    <ConsequenceList
      rows={[
        {
          id: "goal",
          label: "Passes",
          content:
            "Goal she owns: InternationalPartnerOnboardingAndSupplierQualification",
        },
        {
          id: "requests",
          label: "Requests waiting for approval",
          content: (
            <>
              Waiting on Maria-Fernanda Oliveira-Castellanos:{" "}
              <Number>1,284</Number> requests pass to Søren Ødegård-Nyström.
            </>
          ),
        },
      ]}
    />
  ),
  globals: { viewport: { value: "phone", isRotated: false } },
};
