import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, within } from "storybook/test";
import { useRef, useState } from "react";
import { SlotPlaceholder } from "../../../primitives/slot-placeholder";
import {
  createToaster,
  Toast,
  ToastAction,
  ToastRegion,
  ToastTitle,
} from "../../../primitives/toast";
import { roleCapExample } from "../../story-data/registry";
import { member, world } from "../../story-data/world";
import { coreRoles, roleChangeMessage, roleLabel } from "../role-picker";
import { MemberRoster } from "./member-roster";
import {
  memberPerson,
  type Member,
  type MemberRemoval,
  type MemberRosterProps,
} from "./member-types";
import styles from "./member-row.stories.module.css";

const {
  org: { name: organization },
  agents,
} = world;

function agent(id: string, stops: string) {
  const entry = agents.find((candidate) => candidate.id === id);
  if (!entry)
    throw new Error(
      "Member removal effects require a sponsored agent in the sample cast",
    );
  const tone =
    entry.tint === 1 ? "tint-1" : entry.tint === 2 ? "tint-2" : "tint-3";
  return { name: entry.name, harness: entry.harness, tone, stops } as const;
}

type Identity = Pick<Member, "id" | "name" | "role" | "joined">;

function rosterMember(
  { id, name, role, joined }: Identity,
  agentCount: number,
  impact: Member["impact"],
): Member {
  return {
    id,
    name,
    role: role.toLowerCase(),
    agents: agentCount,
    joined,
    impact,
  };
}

function castMember(id: string, impact: Member["impact"]) {
  const record = member(id);
  if (!record)
    throw new Error(
      "Member rows require an organization membership in the sample cast",
    );
  const sponsored = agents.filter(({ sponsor }) => sponsor === record.name);
  return rosterMember(record, sponsored.length, impact);
}

const jordan = castMember("jordan", {
  agents: [],
  passes: "",
});
const miles = castMember("miles", {
  agents: [
    agent(
      "harbor",
      "off Crew launch webinar · 3 tasks canceled · 2 requests withdrawn",
    ),
    agent("tide", "1 task canceled · 2 requests withdrawn"),
  ],
  passes: "2 goals and 4 requests, to each space's owner",
});

const priya = castMember("priya", {
  agents: [agent("quill", "off Crew pricing page · 2 requests withdrawn")],
  passes: "2 goals and 1 request, to each space's owner",
});

const demo: Member[] = [
  jordan,
  castMember("alex", {
    agents: [
      agent(
        "scout",
        "off Vendor payments · 1 task canceled · 1 back to Planned · 2 requests withdrawn",
      ),
    ],
    passes: "1 goal and 3 requests, to each space's owner",
  }),
  castMember("dana", { agents: [], passes: "" }),
  castMember("elena", {
    agents: [agent("lark", "1 request withdrawn")],
    passes: "2 goals and 1 request, to each space's owner",
  }),
  priya,
  miles,
];

const formerMember = {
  ...castMember("dana", { agents: [], passes: "" }),
  left: "Nov 19",
  roleLock: "This person has left Rowanfield.",
};
const serverRoles = [...coreRoles, roleCapExample.option];
const impactFor = (role: string) =>
  role === roleCapExample.option.id
    ? { ...roleCapExample.impact, passesKey: "lark-and-moss-work-to-ana" }
    : undefined;

const { long, short, nonLatin, agent: worstAgent } = world.worstCase;
const harbor = agent("harbor", "no open work");
const withAdditionalAgents = rosterMember(nonLatin, nonLatin.agents, {
  agents: [harbor],
  moreAgents: nonLatin.agents - 1,
  passes: "",
});
const worst: Member[] = [
  jordan,
  rosterMember(long, long.agents, {
    agents: [
      {
        name: worstAgent.name,
        harness: worstAgent.harness,
        stops: "no open work",
      },
    ],
    passes: "",
  }),
  rosterMember(short, short.agents, {
    agents: [],
    passes: "",
  }),
  withAdditionalAgents,
  miles,
];

type Args = Pick<MemberRosterProps, "variant" | "initialSearch"> & {
  worstCase?: boolean;
  viewerId?: string;
  manageOnPhone?: boolean;
  former?: boolean;
  locked?: boolean;
  serverRole?: boolean;
  serverPlaces?: boolean;
};

function Example({
  variant = "table",
  initialSearch,
  worstCase = false,
  viewerId = "jordan",
  manageOnPhone = false,
  former = false,
  locked = false,
  serverRole = false,
  serverPlaces = false,
}: Args) {
  const seed = worstCase
    ? worst
    : demo.map((person) => {
        if (former && person.id === formerMember.id) return formerMember;
        if (locked && person.id === viewerId)
          return { ...person, roleLock: "Set in the server's configuration." };
        return person;
      });
  const roles = serverRole ? serverRoles : coreRoles;
  const [members, setMembers] = useState(seed);
  const [toaster] = useState(() => createToaster());
  const scope = useRef<HTMLElement>(null);
  const canManage =
    (variant !== "phone" || manageOnPhone) &&
    members.find((member) => member.id === viewerId)?.role === "admin";
  const total =
    (worstCase ? world.worstCase.org.members : world.totals.members) +
    members.length -
    seed.length;

  function undoFocus(id: string) {
    requestAnimationFrame(() => {
      scope.current
        ?.querySelector<HTMLElement>(
          `[data-member-id="${CSS.escape(id)}"] button`,
        )
        ?.focus({ preventScroll: true });
    });
  }

  function changeRole(id: string, role: string) {
    const before = members.find((entry) => entry.id === id);
    const option = roles.find(({ id }) => id === role);
    if (!before || !option) return;
    const after = { ...before, role };
    setMembers((current) =>
      current.map((entry) => (entry.id === id ? after : entry)),
    );
    toaster.success(
      roleChangeMessage(
        memberPerson({ organization, viewerId }, before),
        option,
      ),
      {
        action: {
          label: "Undo",
          onAction: () => {
            setMembers((current) =>
              current.map((entry) => (entry === after ? before : entry)),
            );
            undoFocus(id);
          },
        },
      },
    );
  }

  function removeMember(id: string, kind: MemberRemoval) {
    const before = members.find((entry) => entry.id === id);
    if (!before) return;
    setMembers((current) => current.filter((entry) => entry.id !== id));
    toaster.success(
      kind === "leave"
        ? `You left ${organization}`
        : `Removed ${before.name} from ${organization}`,
      {
        action: {
          label: "Undo",
          onAction: () => {
            const followingIds = seed
              .slice(seed.findIndex((entry) => entry.id === id) + 1)
              .map((entry) => entry.id);
            setMembers((current) => {
              if (current.some((entry) => entry.id === id)) return current;
              const nextIndex = current.findIndex((entry) =>
                followingIds.includes(entry.id),
              );
              const insertAt = nextIndex < 0 ? current.length : nextIndex;
              return [
                ...current.slice(0, insertAt),
                before,
                ...current.slice(insertAt),
              ];
            });
            undoFocus(id);
          },
        },
      },
    );
  }

  const Stage = variant === "phone" ? "div" : "main";
  const content = (
    <Stage
      className={styles.stage}
      data-variant={variant}
      ref={(element) => {
        scope.current = element;
      }}
    >
      <MemberRoster
        organizationId="rowanfield"
        organization={organization}
        viewerId={viewerId}
        canManage={canManage}
        roles={roles}
        impactFor={serverRole ? impactFor : undefined}
        members={members}
        total={total}
        variant={variant}
        initialSearch={initialSearch}
        settingsHref={`/${world.org.slug}/settings`}
        allMembersHref={`/${world.org.slug}/settings/members`}
        phoneLinks={{
          inboxHref: `/inbox?namespace=${world.org.slug}`,
          requests: 1,
        }}
        onRoleChange={changeRole}
        onRemove={
          variant !== "phone" || manageOnPhone ? removeMember : undefined
        }
        header={
          serverPlaces ? (
            <SlotPlaceholder name="membersHeader" layout="block" />
          ) : undefined
        }
        rowEnd={
          serverPlaces
            ? () => <SlotPlaceholder name="memberRowEnd" />
            : undefined
        }
        footer={
          serverPlaces ? (
            <SlotPlaceholder name="membersFooter" layout="block" />
          ) : undefined
        }
      />
      <ToastRegion toaster={toaster}>
        {() => (
          <Toast>
            <ToastTitle />
            <ToastAction />
          </Toast>
        )}
      </ToastRegion>
    </Stage>
  );

  return variant === "phone" ? (
    <div className={styles.phone}>
      <PhoneStoryShell tab="Me" inbox={1}>
        {content}
      </PhoneStoryShell>
    </div>
  ) : (
    content
  );
}

const meta = {
  title: "Product/People/MemberRow",
  component: Example,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof Example>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Members: Story = {};
export const NoMatch: Story = { args: { initialSearch: "Zoe" } };
export const TableWorstCase: Story = { args: { worstCase: true } };
export const MembersOnPhone: Story = {
  args: { variant: "phone" },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const PhoneWorstCase: Story = {
  ...MembersOnPhone,
  args: { variant: "phone", worstCase: true },
};
export const AsAdmin: Story = { args: { viewerId: "alex" } };
export const AsMember: Story = { args: { viewerId: "elena" } };
export const MemberDetails: Story = {
  ...MembersOnPhone,
  args: { variant: "phone", manageOnPhone: true, serverRole: false },
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(canvas.getByRole("button", { name: /Elena Ortiz/u }));
  },
};
export const LockedMemberDetails: Story = {
  ...MembersOnPhone,
  args: { variant: "phone", manageOnPhone: true, locked: true },
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: /Jordan Ellis/u }),
    );
  },
};
export const FormerMember: Story = {
  ...MembersOnPhone,
  args: { variant: "phone", former: true },
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(canvas.getByRole("button", { name: /Dana Brooks/u }));
  },
};
function openMemberRemoval(target: Member): NonNullable<Story["play"]> {
  return async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(
      canvas.getByRole("button", {
        name: `More for \u2068${target.name}\u2069`,
      }),
    );
    await userEvent.click(
      await canvas.findByRole("menuitem", {
        name: /Remove from \u2068Rowanfield\u2069/u,
      }),
    );
    const page = within(canvasElement.ownerDocument.body);
    for (const { stops } of target.impact.agents) {
      await expect(
        await page.findByText(stops, { exact: false }),
      ).toBeVisible();
    }
  };
}

export const RemoveAMember: Story = {
  play: openMemberRemoval(priya),
};
export const RemoveAMemberWithMultipleAgents: Story = {
  play: openMemberRemoval(miles),
};
export const RemoveAMemberOpened: Story = {
  play: async (context) => {
    await RemoveAMember.play?.(context);
    const page = within(context.canvasElement.ownerDocument.body);
    await context.userEvent.click(
      await page.findByRole("button", { name: "See what changes" }),
    );
    await expect(
      await page.findByRole("heading", { name: "Passes on" }),
    ).toBeVisible();
  },
};
export const RemoveWithAdditionalAgentsOpened: Story = {
  args: { worstCase: true },
  play: async (context) => {
    await openMemberRemoval(withAdditionalAgents)(context);
    const page = within(context.canvasElement.ownerDocument.body);
    await context.userEvent.click(
      await page.findByRole("button", { name: "See what changes" }),
    );
    await expect(await page.findByText(harbor.stops)).toBeVisible();
  },
};
export const RemoveWithNoWork: Story = {
  play: openMemberRemoval(formerMember),
};
export const GiveARoleThatCapsSpaceRoles: Story = {
  args: { serverRole: true },
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(
      canvas.getByRole("button", {
        name: `Role for \u2068${priya.name}\u2069: ${roleLabel(coreRoles, priya.role)}`,
      }),
    );
    await userEvent.click(
      await canvas.findByRole("menuitemradio", { name: /^Viewer\b/u }),
    );
  },
};
export const WithServerPlaces: Story = {
  args: { serverPlaces: true },
};
