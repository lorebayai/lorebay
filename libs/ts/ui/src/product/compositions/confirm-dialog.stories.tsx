import { policyErasure, policyVersions } from "../story-data/history-examples";
import { refundEntries } from "../story-data/work-examples";
import { larkDeparture } from "../story-data/work-examples";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { expect, waitFor, within } from "storybook/test";
import {
  ConfirmDialog,
  type ConfirmDialogProps,
} from "../../patterns/confirm-dialog";
import {
  eraseVersion,
  ReasonStory,
} from "../../patterns/confirm-dialog/confirm-dialog.examples";
import { Link } from "../../primitives/link";
import { usePhonePreference } from "../../primitives/popover/use-opens-as-sheet";
import { Notice } from "../../primitives/notice";
import { Button } from "../../primitives/button";
import { CopyButton } from "../../primitives/copy-button";
import { ManualCopy } from "../shared/manual-copy";
import { MemberRoster } from "../people/member-row";
import { coreRoles } from "../people/role-picker";
import { ImpactFace, ImpactSummary } from "../shared/change-summary";
import { rightToLeft } from "../story-data/right-to-left";
import { person, world } from "../story-data/world";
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
  const [manualAttempt, setManualAttempt] = useState(0);
  const prompt = `Stop your work in ${world.org.name}.`;
  return (
    <>
      <CopyButton
        label="Copy a stop prompt"
        text={prompt}
        size={phone ? "touch" : "md"}
        persistFailure
        failureAnnouncement=""
        onClick={() => {
          setFailed(false);
        }}
        onResult={(result) => {
          if (result === "failed") setManualAttempt((attempt) => attempt + 1);
          setFailed(result === "failed");
        }}
      />
      {failed && (
        <ManualCopy
          key={manualAttempt}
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

const phone = { viewport: { value: "phone", isRotated: false } };
function sample<T>(entry: T | undefined): T {
  if (entry === undefined) throw new Error("Missing removal sample.");
  return entry;
}

const priya = sample(person("priya"));
const jordan = sample(person("jordan"));
const miles = sample(person("miles"));
const largeTakeovers = [
  jordan,
  miles,
  ...world.people.filter(({ id }) => id !== jordan.id && id !== miles.id),
];
const quill = sample(
  world.agents.find(({ sponsorId }) => sponsorId === priya.id),
);
const takeoverGoals = [
  sample(world.goals.find(({ id }) => id === "gid-crew-launch")),
  sample(world.goals.find(({ id }) => id === "gid-crew-pricing-target")),
];
const rtlSubject = sample(rightToLeft.people[0]);
const rtlRecipient = sample(rightToLeft.people[1]);

function firstName(name: string) {
  return name.split(" ")[0] ?? name;
}
const sampleRoster = [world.worstCase.long, ...world.people].map(
  ({ id, name }) => {
    const membership =
      world.members.find((entry) => entry.id === id) ?? world.worstCase.long;
    return {
      id,
      name,
      role: membership.role.toLowerCase(),
      joined: membership.joined,
      agents: world.agents.filter(({ sponsorId }) => sponsorId === id).length,
      impact: { agents: [], passes: "" },
    };
  },
);

function Removal({
  presentation = "auto",
  example = "normal",
}: Pick<ConfirmDialogProps, "presentation"> & {
  example?:
    | "normal"
    | "long"
    | "large-count"
    | "zero"
    | "refused"
    | "working"
    | "rtl"
    | "third-answer";
}) {
  const narrow = usePhonePreference();
  const large = example === "large-count";
  const long = example === "long" || large;
  const zero = example === "zero";
  const rtl = example === "rtl";
  const subject = long ? world.worstCase.long : priya;
  const name = rtl ? rtlSubject : subject.name;
  const first = firstName(name);
  const [refusal, setRefusal] = useState(false);
  const namedTakeovers = large
    ? largeTakeovers
    : long
      ? [jordan, miles]
      : [jordan];
  const tasksCanceled = large ? 1284 : long ? 128 : 2;
  const taskRows = world.tasks
    .slice(0, 4)
    .map((task) => ({ id: task.id, label: task.title }));
  const figures = zero
    ? []
    : [
        {
          id: "tasks",
          count: tasksCanceled,
          label: rtl ? "مهمات أُلغيت" : "Tasks canceled",
          rows: taskRows,
        },
        {
          id: "agents",
          count: long ? 12 : 1,
          label: rtl ? "وكيل توقف" : long ? "Agents stop" : "Agent stops",
          rows: [{ id: quill.id, label: quill.name }],
        },
      ];
  const takeovers = zero
    ? []
    : namedTakeovers.map((person) => ({
        ...person,
        name: rtl ? rtlRecipient : person.name,
        rows: takeoverGoals.map(({ id, name }) => ({ id, label: name })),
      }));

  return (
    <>
      <MemberRoster
        organizationId={world.org.id}
        organization={world.org.name}
        viewerId="elena"
        members={sampleRoster}
        total={sampleRoster.length}
        roles={coreRoles}
        canManage={false}
        allMembersHref="#members"
        variant={narrow ? "phone" : "table"}
      />
      <ConfirmDialog
        presentation={presentation}
        defaultOpen
        title={
          rtl ? (
            `إزالة ${name}؟`
          ) : (
            <>
              Remove <bdi>{name}</bdi>?
            </>
          )
        }
        tone="danger"
        face={<ImpactFace name={name} photo={long ? undefined : priya.photo} />}
        layout="impact"
        width="reading"
        confirmLabel={rtl ? `إزالة ${first}` : `Remove ${first}`}
        cancelLabel={rtl ? "إلغاء" : "Cancel"}
        confirmLoading={example === "working"}
        confirmLoadingLabel={`Removing ${first}`}
        notice={
          refusal ? (
            <Notice tone="danger">
              Give the Crew launch space another owner first.
            </Notice>
          ) : undefined
        }
        thirdAnswer={
          example === "third-answer" ? (
            <Link variant="place" href="#members">
              See member
            </Link>
          ) : undefined
        }
        onConfirm={() => {
          if (example !== "refused") return;
          setRefusal(true);
          return Promise.reject(new Error("A new owner is required."));
        }}
      >
        <ImpactSummary figures={figures} takeovers={takeovers} />
        <p>Past work stays. Sign-ins and tokens end.</p>
      </ConfirmDialog>
    </>
  );
}

const removal = {
  parameters: { layout: "fullscreen" },
  tags: ["rtl"],
} satisfies Story;

export const RemovalClosed: Story = {
  ...removal,
  render: () => <Removal />,
};

export const RemovalOnPhone: Story = {
  ...removal,
  globals: phone,
  render: () => <Removal presentation="sheet" />,
};

export const RemovalOpen: Story = {
  ...RemovalClosed,
  play: async ({ canvasElement, userEvent }) => {
    const dialog = await within(canvasElement.ownerDocument.body).findByRole(
      "alertdialog",
    );
    const figure = within(dialog).getByRole("button", {
      name: /2 Tasks canceled/u,
    });
    await userEvent.click(figure);
    await expect(figure).toHaveAttribute("aria-expanded", "true");
    await expect(
      within(dialog).getByText(sample(world.tasks[0]).title),
    ).toBeVisible();
  },
};

export const RemovalOpenOnPhone: Story = {
  ...RemovalOnPhone,
  play: RemovalOpen.play,
};

export const RemovalLongName: Story = {
  ...removal,
  render: () => <Removal example="long" />,
};
export const RemovalLongNameOnPhone: Story = {
  ...RemovalLongName,
  globals: phone,
  render: () => <Removal presentation="sheet" example="long" />,
};
export const RemovalLargeCount: Story = {
  ...removal,
  render: () => <Removal example="large-count" />,
};
export const RemovalLargeCountOnPhone: Story = {
  ...removal,
  globals: phone,
  render: () => <Removal presentation="sheet" example="large-count" />,
};
export const RemovalZero: Story = {
  ...removal,
  render: () => <Removal example="zero" />,
};
export const RemovalRefused: Story = {
  ...removal,
  render: () => <Removal example="refused" />,
  play: async ({ canvasElement, userEvent }) => {
    const dialog = await within(canvasElement.ownerDocument.body).findByRole(
      "alertdialog",
    );
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Remove Priya" }),
    );
    await expect(
      within(dialog).getByText(
        "Give the Crew launch space another owner first.",
      ),
    ).toBeVisible();
  },
};
export const RemovalWorking: Story = {
  ...removal,
  render: () => <Removal example="working" />,
};
export const RemovalWithThirdAnswer: Story = {
  ...removal,
  render: () => <Removal example="third-answer" />,
};
export const RemovalRightToLeft: Story = {
  parameters: removal.parameters,
  globals: { ...phone, direction: "rtl" },
  render: () => <Removal presentation="sheet" example="rtl" />,
};
