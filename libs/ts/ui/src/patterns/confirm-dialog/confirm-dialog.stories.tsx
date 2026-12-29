"use client";

import type { Meta, StoryObj } from "@storybook/react-vite";
import { createAlertDialogController } from "@ui-sdk/react/alert-dialog";
import { useState } from "react";
import { userEvent as storyUserEvent, within } from "storybook/test";
import { Avatar, AvatarFallback } from "../../primitives/avatar";
import { Button } from "../../primitives/button";
import { Notice } from "../../primitives/notice";
import { Breadcrumb } from "../breadcrumb";
import { ConsequenceList } from "../consequence-list";
import {
  rowanfieldDeletionCounts,
  rowanfieldRetainedRecords,
  MemberRemovalExample,
  memberRemovalRequests,
} from "../consequence-list/consequence-list.examples";
import { eraseVersion, ReasonStory } from "./confirm-dialog.examples";
import { ConfirmDialog, type ConfirmDialogProps } from "./confirm-dialog";
import styles from "./confirm-dialog.stories.module.css";

const meta = {
  title: "Patterns/ConfirmDialog",
  component: ConfirmDialog,
  tags: ["autodocs"],
  args: {
    trigger: <Button>Archive space</Button>,
    title: "Archive Vendor payments?",
    description:
      "Agents stop working on it. Its tasks, files and Knowledge stay readable.",
    confirmLabel: "Archive",
    cancelLabel: "Keep it active",
  },
} satisfies Meta<typeof ConfirmDialog>;

export default meta;
type Story = StoryObj<typeof meta>;

const removeMember = {
  trigger: <Button>Remove member</Button>,
  title: "Remove Priya Nair from Rowanfield?",
  description: "Priya will lose access to Rowanfield and its spaces.",
  confirmLabel: "Remove Priya Nair",
  cancelLabel: "Keep Priya Nair",
  tone: "danger",
} satisfies ConfirmDialogProps;

const confirmRemoval: NonNullable<Story["play"]> = async ({
  canvas,
  canvasElement,
}) => {
  await storyUserEvent.click(
    canvas.getByRole("button", { name: "Remove member" }),
  );
  const dialog = await within(canvasElement.ownerDocument.body).findByRole(
    "alertdialog",
  );
  await storyUserEvent.click(
    within(dialog).getByRole("button", { name: "Remove Priya Nair" }),
  );
};

export const Default: Story = {};

export const Danger: Story = {
  args: removeMember,
};

function AlertControllerStory(args: ConfirmDialogProps) {
  const [controller] = useState(() => createAlertDialogController());

  return <ConfirmDialog {...args} controller={controller} />;
}

export const AlertController: Story = {
  tags: ["rtl"],
  args: { ...removeMember, defaultOpen: true },
  render: (args) => <AlertControllerStory {...args} />,
};

export const Pending: Story = {
  args: {
    ...removeMember,
    pendingAnnouncement: "Removing Priya Nair",
    onConfirm: () => new Promise((resolve) => setTimeout(resolve, 4000)),
  },
  play: confirmRemoval,
};

const failureMessage = "Priya Nair is still a member. Try again in a moment.";

function FailedConfirm(props: ConfirmDialogProps) {
  const [failed, setFailed] = useState(false);

  function remove() {
    setFailed(true);
    return Promise.reject(new Error(failureMessage));
  }

  return (
    <ConfirmDialog {...props} onConfirm={remove}>
      {failed && (
        <Notice role="alert" tone="danger" title="Couldn’t remove Priya Nair">
          {failureMessage}
        </Notice>
      )}
    </ConfirmDialog>
  );
}

export const Failed: Story = {
  args: removeMember,
  render: (args) => <FailedConfirm {...args} />,
  play: confirmRemoval,
};

export const OnPhone: Story = {
  tags: ["rtl"],
  args: { ...removeMember, defaultOpen: true, presentation: "sheet" },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const LongContent: Story = {
  args: {
    ...removeMember,
    defaultOpen: true,
    presentation: "sheet",
    title: "Remove Priya Nair from Rowanfield, Ops & support and Crew launch?",
    description:
      "Priya will lose access to Rowanfield’s spaces, including Ops & support and Crew launch, and to the goals she leads there. Her tasks and comments stay in each space.",
    confirmLabel: "Remove Priya Nair from the organization",
    cancelLabel: "Keep Priya Nair in the organization",
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

const removalSpace = { label: "Customer research", href: "#research" };

const removeMiles = {
  trigger: <Button size="sm">Open again</Button>,
  defaultOpen: true,
  title: `Remove Miles Carter from ${removalSpace.label}?`,
  confirmLabel: "Remove Miles",
  cancelLabel: "Keep Miles",
  tone: "danger",
} satisfies ConfirmDialogProps;

const deleteRowanfield = {
  trigger: <Button>Open again</Button>,
  defaultOpen: true,
  variant: "type-to-confirm",
  title: "Delete Rowanfield for good?",
  description: "This happens now and cannot be undone.",
  confirmLabel: "Delete Rowanfield and its data",
  cancelLabel: "Keep Rowanfield",
  tone: "danger",
  confirmationText: "rowanfield",
  confirmationLabel: (
    <>
      Type <code>rowanfield</code> to confirm
    </>
  ),
  mismatchMessage: "That doesn't match rowanfield.",
  blockedLabel: "Type rowanfield to delete",
} satisfies ConfirmDialogProps;

const researchPeople = [
  ["Jordan Ellis", "Admin"],
  ["Dana Brooks", "Member"],
  ["Priya Nair", "Member"],
  ["Miles Carter", "Member"],
] as const;

function RemovalStory(args: ConfirmDialogProps) {
  const [removed, setRemoved] = useState(false);
  return (
    <div className={styles.page}>
      <div className={styles.pageTop}>
        <Breadcrumb ancestors={[removalSpace]} current="People" />
        <ConfirmDialog
          {...args}
          consequences={
            <MemberRemovalExample
              className={styles.consequences}
              requests={memberRemovalRequests}
            />
          }
          onOpenChange={(open) => {
            if (open) setRemoved(false);
          }}
          onConfirm={() => {
            setRemoved(true);
          }}
        />
      </div>
      <div className={styles.pageBody}>
        <ul
          className={styles.people}
          aria-label={`People in ${removalSpace.label}`}
        >
          {researchPeople
            .filter(([name]) => !removed || name !== "Miles Carter")
            .map(([name, role]) => (
              <li key={name}>
                <Avatar size="sm" aria-hidden="true">
                  <AvatarFallback>{name[0]}</AvatarFallback>
                </Avatar>
                <span>{name}</span>
                <small>{role}</small>
              </li>
            ))}
        </ul>
        {removed && (
          <Notice role="status" tone="success" variant="boxed">
            Miles Carter is out of {removalSpace.label}. G-2 and 2 requests now
            wait on you.
          </Notice>
        )}
      </div>
    </div>
  );
}

export const WithConsequences: Story = {
  args: { ...removeMiles, description: undefined },
  render: (args) => <RemovalStory {...args} />,
};

export const DisabledWithConsequences: Story = {
  args: { ...removeMiles, confirmDisabled: true },
  render: (args) => (
    <ConfirmDialog
      {...args}
      consequences={<MemberRemovalExample requests={memberRemovalRequests} />}
    />
  ),
};

function DeletionStory(args: ConfirmDialogProps) {
  const [deleted, setDeleted] = useState(false);
  return (
    <div className={styles.stage}>
      <ConfirmDialog
        {...args}
        consequences={
          <ConsequenceList
            className={styles.consequences}
            variant="counts"
            label="Goes"
            items={rowanfieldDeletionCounts}
            rows={rowanfieldRetainedRecords}
          />
        }
        secondaryAction={
          <a
            className={styles.export}
            download="rowanfield.txt"
            href="data:text/plain,Rowanfield"
          >
            Export Rowanfield’s data first ›
          </a>
        }
        onOpenChange={(open) => {
          if (open) setDeleted(false);
        }}
        onConfirm={() => {
          setDeleted(true);
        }}
      />
      <h3>Rowanfield · Settings</h3>
      <p>Delete Rowanfield and its data</p>
      {deleted && (
        <Notice role="status" tone="success" variant="boxed">
          Rowanfield and its data are deleted for good.
        </Notice>
      )}
    </div>
  );
}

export const TypeToConfirm: Story = {
  args: deleteRowanfield,
  render: (args) => <DeletionStory {...args} />,
};

function confirmInput(value: string, blur = false): NonNullable<Story["play"]> {
  return async ({ canvasElement }) => {
    const dialog = await within(canvasElement.ownerDocument.body).findByRole(
      "alertdialog",
    );
    await storyUserEvent.type(
      within(dialog).getByRole("textbox", {
        name: "Type rowanfield to confirm",
      }),
      value,
    );
    if (blur) {
      within(dialog).getByRole("button", { name: "Keep Rowanfield" }).focus();
    }
  };
}

export const Typing: Story = { ...TypeToConfirm, play: confirmInput("row") };
export const Mismatch: Story = {
  ...TypeToConfirm,
  play: confirmInput("rowx", true),
};
export const Matched: Story = {
  ...TypeToConfirm,
  play: confirmInput("rowanfield"),
};

export const FullScreenOnAPhone: Story = {
  name: "Full screen on a phone",
  args: {
    defaultOpen: true,
    presentation: "full",
    variant: "counted-effects",
    layout: "sectioned",
    tone: "danger",
    title: "Remove Priya Nair from Rowanfield?",
    description: undefined,
    cancelLabel: "Keep Priya Nair",
    confirmLabel: "Remove Priya Nair",
    sections: [
      {
        heading: "Access",
        contentStyle: "plain",
        content: (
          <p>
            Priya Nair loses access to Rowanfield. Their work stays as a former
            member’s.
          </p>
        ),
      },
      {
        heading: "What stops",
        rows: [
          ["1 pursuit", "Released"],
          ["1 task", "Canceled"],
          ["1 planned task", "Returned to Planned"],
          ["1 task request", "Withdrawn"],
        ],
      },
      {
        heading: "Who takes over",
        rows: [
          ["1 goal · Launch FAQ", "Jordan Ellis"],
          ["1 request · Crew copy review", "Jordan Ellis"],
        ],
      },
    ],
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const TypeToConfirmFullScreenOnAPhone: Story = {
  ...TypeToConfirm,
  name: "Type to confirm, full screen on a phone",
  args: {
    ...deleteRowanfield,
    presentation: "full",
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ConfirmFirstSheet: Story = {
  args: {
    ...deleteRowanfield,
    presentation: "sheet",
    confirmLabel: "Delete Rowanfield and 顧客調査チーム’s organization data",
    cancelLabel: "Keep Rowanfield and 顧客調査チーム’s organization data",
    blockedLabel: "Type rowanfield to delete the organization and its data",
  },
  globals: OnPhone.globals,
};

export const ConfirmFirstSheetMatched: Story = {
  ...ConfirmFirstSheet,
  play: async ({ canvasElement }) => {
    const dialog = await within(canvasElement.ownerDocument.body).findByRole(
      "alertdialog",
    );
    await storyUserEvent.type(
      within(dialog).getByRole("textbox", {
        name: "Type rowanfield to confirm",
      }),
      "rowanfield",
    );
    await storyUserEvent.tab();
  },
};

export const RequiredReason: Story = {
  args: eraseVersion,
  render: (args) => <ReasonStory args={args} />,
};

export const ReasonChosen: Story = {
  ...RequiredReason,
  render: (args) => (
    <ReasonStory
      args={args}
      initialValue={{ selectedId: "old-draft", text: "" }}
    />
  ),
};

export const ReasonWritten: Story = {
  ...RequiredReason,
  render: (args) => (
    <ReasonStory
      args={args}
      initialValue={{ selectedId: null, text: "Superseded by v3" }}
    />
  ),
};

export const CountedEffectsWithEmail: Story = {
  args: {
    defaultOpen: true,
    variant: "counted-effects",
    title: "Delete your account for good?",
    description: "This happens now and cannot be undone.",
    sections: [
      {
        id: "personal",
        heading: "Goes from your account",
        rows: [["1 personal space", "Deleted"]],
      },
      {
        id: "org-rowanfield",
        heading: "Stops in Rowanfield",
        rows: [[<strong>Moss</strong>, "Disconnects", "agent-moss"]],
      },
    ],
    confirmation: {
      confirmationText: "elena@rowanfield.example",
      confirmationLabel: "Type your email to confirm",
      blockedLabel: "Enter your email to delete",
      mismatchMessage: "That doesn’t match your email.",
      inputMode: "email",
      required: true,
    },
    tone: "danger",
    confirmLabel: "Delete my account",
    cancelLabel: "Keep my account",
  },
};

export const CountedEffectsWithEmailOnPhone: Story = {
  ...CountedEffectsWithEmail,
  args: { ...CountedEffectsWithEmail.args, presentation: "sheet" },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SectionedAccessOnly: Story = {
  args: { ...removeMember, defaultOpen: true, layout: "sectioned" },
};

export const SectionedAccessOnlyOnPhone: Story = {
  args: { ...SectionedAccessOnly.args, presentation: "sheet" },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SectionedEffectsOnPhone: Story = {
  args: {
    ...SectionedAccessOnlyOnPhone.args,
    description: undefined,
    variant: "counted-effects",
    sections: [
      {
        heading: "Access",
        content: <p>{removeMember.description}</p>,
        contentStyle: "plain",
      },
      {
        heading: "What stops",
        rows: [["1 personal token", "Ends"]],
      },
      {
        heading: "Who takes over",
        rows: [["1 goal in 1 private space", "Its space owner"]],
      },
    ],
  },
  globals: SectionedAccessOnlyOnPhone.globals,
};

const leaveMembership = {
  trigger: <Button>Leave organization…</Button>,
  title: "Leave Rowanfield?",
  layout: "membership-departure",
  tone: "danger",
  confirmLabel: "Leave Rowanfield",
  cancelLabel: "Keep my membership",
} satisfies ConfirmDialogProps;

export const LeaveWithNoWork: Story = {
  args: {
    ...leaveMembership,
    presentation: "dialog",
    description: "You lose access to Rowanfield now.",
    defaultOpen: true,
  },
};

export const LeaveWithNoWorkOnPhone: Story = {
  ...LeaveWithNoWork,
  args: { ...LeaveWithNoWork.args, presentation: "sheet" },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const LeaveWithCountedEffectsOnPhone: Story = {
  ...LeaveWithNoWorkOnPhone,
  args: {
    ...leaveMembership,
    defaultOpen: true,
    presentation: "sheet",
    variant: "counted-effects",
    sections: [
      {
        heading: "Access",
        content: (
          <p>
            You lose access to Rowanfield now. What you made there stays as a
            former member’s.
          </p>
        ),
      },
      {
        heading: "What stops",
        rows: [
          ["1 pursuit", "Released"],
          ["1 task", "Canceled"],
          ["2 personal tokens", "End"],
          ["1 CLI sign-in", "Ends"],
        ],
      },
      {
        heading: "Who takes over",
        rows: [
          ["2 goals", "Jordan Ellis"],
          ["1 space request", "Its space owner"],
        ],
      },
    ],
  },
};

export const TokenRevocation: Story = {
  args: {
    open: true,
    presentation: "dialog",
    title: "Revoke ci-export?",
    description:
      "This token acts in Rowanfield. Its next call will be refused.",
    tone: "danger",
    confirmLabel: "Revoke token",
    cancelLabel: "Keep token",
  },
};

export const EnlargedCountedEffectsOnPhone: Story = {
  ...SectionedEffectsOnPhone,
  decorators: [
    (Story) => (
      <div className={styles.enlarged}>
        <Story />
      </div>
    ),
  ],
  args: {
    ...SectionedEffectsOnPhone.args,
    title: "Remove Miles Carter from Crew launch?",
    description:
      "If you remove Miles, he will lose access. His work stays attributed to him.",
  },
};

const summaryQuestionArgs = {
  open: true,
  presentation: "dialog",
  variant: "summary",
  width: "question",
  tone: "danger",
  title: "Remove Priya Nair?",
  description: "Priya loses access to Rowanfield. Agents disconnect.",
  summaryRows: [
    { id: "owner", label: "Crew launch", value: "Jordan becomes Owner" },
    { id: "goal", label: "Goal: Launch FAQ", value: "Passes to Jordan" },
    { id: "private", label: "1 private goal", value: "Its space’s Owner" },
  ],
  disclosureLabel: "See what changes",
  disclosureSections: [
    {
      heading: "What stops",
      rows: [
        ["Quill", "Disconnected"],
        ["1 task canceled", "Canceled"],
      ],
    },
    {
      heading: "Who takes over",
      rows: [
        ["Launch FAQ", "Jordan Ellis"],
        ["1 goal in 1 private space", "Its space’s Owner"],
      ],
    },
  ],
  confirmLabel: "Remove",
  cancelLabel: "Cancel",
} satisfies ConfirmDialogProps;

export const SummaryQuestion: Story = {
  args: summaryQuestionArgs,
};

export const SummaryQuestionOnPhone: Story = {
  ...SummaryQuestion,
  tags: ["rtl"],
  args: {
    ...summaryQuestionArgs,
    presentation: "sheet",
    phoneSummary:
      "Priya loses access. Crew launch and Launch FAQ pass to Jordan.",
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

const questionSheetArgs = {
  defaultOpen: true,
  presentation: "dialog",
  tone: "danger",
  title: "Remove Priya Nair?",
  description: "Priya and Tide lose access to Rowanfield now.",
  facts: [
    ["Tide’s open task, 1 request", "Canceled / Withdrawn", "canceled"],
    ["4 goals, 3 requests", "Go to Miles Carter and others", "handoffs"],
    ["1 request", "Waiting on nobody yet", "unassigned"],
  ],
  details: [
    {
      id: "tide",
      heading: "Tide",
      rows: [
        ["Tide", "Disconnected", "tide-disc"],
        ["1 planned task, 1 goal it worked on", "Free for others", "tide-free"],
      ],
    },
    {
      id: "crew",
      heading: "Crew launch",
      rows: [["Launch FAQ, 2 requests", "Miles Carter", "crew-handoff"]],
    },
    {
      id: "priya",
      heading: "Priya",
      rows: [
        ["What Priya made", "Stays", "priya-stays"],
        ["Personal token, Command line, Webhook", "Ends", "priya-ends"],
      ],
    },
  ],
  cancelLabel: "Cancel",
  confirmLabel: "Remove",
} satisfies ConfirmDialogProps;

export const FactsAndDetails: Story = {
  args: questionSheetArgs,
};

export const FactsAndDetailsOpen: Story = {
  args: questionSheetArgs,
  play: async ({ canvasElement }) => {
    const dialog = await within(canvasElement.ownerDocument.body).findByRole(
      "alertdialog",
    );
    await storyUserEvent.click(
      within(dialog).getByRole("button", { name: "See what changes" }),
    );
  },
};

export const FactsAndDetailsOnPhone: Story = {
  args: {
    ...questionSheetArgs,
    presentation: "sheet",
    description:
      "Priya and Tide lose access to Rowanfield now. Tide’s open task is canceled and 1 request is withdrawn. Priya’s 4 goals and 3 requests go to Miles Carter and others.",
    facts: [["1 request", "Waiting on nobody yet", "unassigned"]],
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const FactsAndDetailsOnPhoneOpen: Story = {
  ...FactsAndDetailsOnPhone,
  play: async ({ canvasElement }) => {
    const dialog = await within(canvasElement.ownerDocument.body).findByRole(
      "alertdialog",
    );
    await storyUserEvent.click(
      within(dialog).getByRole("button", { name: "See what changes" }),
    );
  },
};
