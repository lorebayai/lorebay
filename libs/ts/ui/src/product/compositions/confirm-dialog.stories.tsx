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
import { Avatar, AvatarFallback } from "../../primitives/avatar";
import { Link } from "../../primitives/link";
import { usePhonePreference } from "../../primitives/popover/use-opens-as-sheet";
import { Notice } from "../../primitives/notice";
import { Button } from "../../primitives/button";
import { CopyButton } from "../../primitives/copy-button";
import { ManualCopy } from "../shared/manual-copy";
import { MemberRoster } from "../people/member-row";
import { coreRoles } from "../people/role-picker";
import { AgentMark } from "../shared/agent-mark";
import {
  ChangeSummary,
  LossRows,
  TakeoverRows,
  type LossRowItem,
} from "../shared/change-summary";
import { personInitials } from "../shared/person-initials";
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

function Face({ name, large }: { name: string; large?: boolean }) {
  return (
    <Avatar aria-hidden="true" size={large ? "lg" : "md"}>
      <AvatarFallback>{personInitials(name)}</AvatarFallback>
    </Avatar>
  );
}

const counted = (id: string, count: number, text: string): LossRowItem => ({
  id,
  count,
  text,
  sentence: `${count.toLocaleString("en")} ${text}`,
  tone: "loss",
});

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
  const goalCounts = example === "long" ? [9, 3] : [];
  const people = namedTakeovers.map(({ id, name }, index) => ({
    id,
    face: <Face name={rtl ? rtlRecipient : name} />,
    text: rtl
      ? `${rtlRecipient} يتولى هدفين`
      : `${firstName(name)} takes over ${String(goalCounts[index] ?? 2)} goals`,
  }));
  const extraPeople = large ? people.length - 3 : 2;
  const extraTakeovers = large
    ? "more people take over 2 goals each"
    : "more take over 1 goal each";
  const tasksCanceled = large ? 1284 : long ? 128 : 2;
  const closed = [
    counted(
      "spaces",
      zero ? 0 : long ? 14 : 3,
      rtl ? "مساحات أُغلقت" : `spaces closed to ${first}`,
    ),
    counted(
      "tasks",
      zero ? 0 : tasksCanceled,
      rtl
        ? "مهمات أُلغيت"
        : example === "long"
          ? "tasks canceled, 12 agents stop"
          : `tasks canceled, ${quill.name} stops`,
    ),
    counted(
      "requests",
      zero || example === "long" ? 0 : 1,
      rtl ? "طلب سُحب" : "request withdrawn",
    ),
  ];
  if (long) {
    closed.push({
      id: "private",
      count: 1,
      text: `private space opens to ${firstName(jordan.name)}`,
      sentence: `1 private space opens to ${firstName(jordan.name)}`,
      tone: "warning",
    });
  }
  const expanded = (
    <ChangeSummary
      groups={[
        {
          id: subject.id,
          heading: `${first} leaves`,
          face: narrow ? <Face name={name} /> : undefined,
          items: [
            counted("spaces", long ? 14 : 3, "spaces closed"),
            counted("tools", 1, "terminal signed out"),
            counted("connections", 1, "token and 1 webhook end"),
          ],
        },
        {
          id: quill.id,
          heading: `${quill.name} stops`,
          face: (
            <AgentMark
              badge="corner"
              harness={quill.harness}
              hideName
              name={quill.name}
              size="md"
            />
          ),
          items: [
            counted("tasks", tasksCanceled, "tasks canceled"),
            counted("requests", 1, "request withdrawn"),
            { id: "goal", text: "1 goal needs a new agent" },
          ],
        },
        {
          id: jordan.id,
          heading: `${firstName(jordan.name)} takes over`,
          face: <Face name={jordan.name} />,
          items: [
            ...takeoverGoals.map(({ id, name }) => ({ id, text: name })),
            { id: "requests", text: "1 open request" },
          ],
        },
        {
          id: "retained-work",
          heading: `${first}’s work stays`,
          muted: true,
          items: [
            {
              id: "work",
              text: "Everyone still sees it, as a former member’s.",
            },
          ],
        },
      ]}
    />
  );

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
        face={<Face name={name} large />}
        lossRows={<LossRows items={closed} />}
        takeovers={
          !zero && (
            <TakeoverRows
              people={people}
              overflow={
                long
                  ? {
                      id: "more",
                      count: extraPeople,
                      text: extraTakeovers,
                      sentence: `${String(extraPeople)} ${extraTakeovers}`,
                    }
                  : undefined
              }
            />
          )
        }
        changes={zero ? undefined : expanded}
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
      />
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
    const fold = within(dialog).getByRole("button", {
      name: "See what changes",
    });
    await userEvent.click(fold);
    await expect(fold).toHaveAttribute("aria-expanded", "true");
    await expect(
      within(dialog).getByRole("heading", { name: "Priya leaves" }),
    ).toBeVisible();
  },
};

export const RemovalOpenOnPhone: Story = {
  ...RemovalOnPhone,
  play: async ({ canvasElement, userEvent }) => {
    const dialog = await within(canvasElement.ownerDocument.body).findByRole(
      "alertdialog",
    );
    await userEvent.click(
      within(dialog).getByRole("button", { name: "See what changes" }),
    );
    await expect(
      within(dialog).getByRole("button", { name: "Back" }),
    ).toBeVisible();
  },
};

export const RemovalLongName: Story = {
  ...removal,
  render: () => <Removal example="long" />,
  play: async ({ canvasElement }) => {
    const dialog = await within(canvasElement.ownerDocument.body).findByRole(
      "alertdialog",
    );
    await waitFor(async () => {
      await expect(
        within(dialog).getByText("more take over 1 goal each", { exact: true }),
      ).toBeVisible();
    });
  },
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
