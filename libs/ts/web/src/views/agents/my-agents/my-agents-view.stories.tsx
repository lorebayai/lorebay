import { PersonalFirstSpaceStory } from "../../../sample/personal-first-space-story";
import { Button } from "@lorebay/ui/button";
import { SlotPlaceholder } from "@lorebay/ui/slot-placeholder";
import { EnlargedText, world } from "@lorebay/ui/story-data";
import { useState, useSyncExternalStore, type ComponentProps } from "react";
import {
  agentAnswerKey,
  StandaloneAgentAnswerWorld,
  useStandaloneAgentAnswerWorld,
  type AgentAnswerSubject,
} from "../../../sample/story-session";
import {
  emptyMyAgentsWidgets,
  myAgentsWidgets,
} from "../../../sample/my-agents-band";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, waitFor, within } from "storybook/test";
import { PeopleAgentsStory } from "../../../sample/people-agents-story";
import {
  blockingAgentTask,
  failedAgentTask,
} from "../../../sample/agent-status";
import {
  agentServer,
  firstSpace,
  joinTargets,
  joinTools,
  singleIdleAgent,
  singleLongAgent,
  singleNeedsSignInAgent,
  singleNewAgent,
  singleWorkingAgent,
} from "../../../sample/people";
import { ConnectAiCard } from "../connect-ai/connect-ai";
import { routePath } from "../../../routes";

const meta = {
  title: "Agents/My agents",
  component: PeopleAgentsStory,
  render: (args) => <FreshAgentStory key={args.mode} {...args} />,
  parameters: { layout: "fullscreen" },
  args: { mode: "default" },
} satisfies Meta<typeof PeopleAgentsStory>;
export default meta;

type Story = StoryObj<typeof meta>;
type StoryPlay = NonNullable<Story["play"]>;

const disconnectBelowRosterThreshold: StoryPlay = async ({
  canvas,
  canvasElement,
  userEvent,
}) => {
  const page = within(canvasElement.ownerDocument.body);
  const roster = within(canvas.getByRole("region", { name: "My agents" }));
  const agentRows = () =>
    roster
      .queryAllByRole("listitem")
      .filter((item) => item.hasAttribute("data-roster-row"));
  await expect(agentRows()).toHaveLength(6);

  const filterBtn = canvas.queryByRole("button", { name: /^Filters?$/u });
  if (filterBtn) {
    const staged = filterBtn.textContent.trim() === "Filters";
    await userEvent.click(filterBtn);
    if (staged) {
      const sheet = within(await page.findByRole("dialog"));
      await userEvent.click(
        await sheet.findByRole("checkbox", { name: /^Idle/u }),
      );
      await userEvent.click(sheet.getByRole("button", { name: /^Show /u }));
    } else {
      await userEvent.click(
        await page.findByRole("menuitemcheckbox", { name: /^Idle/u }),
      );
      await userEvent.keyboard("{Escape}");
    }
    await expect(agentRows()).toHaveLength(2);
  }
  const search = canvas.queryByRole("button", { name: "Search agents" });
  if (search) await userEvent.click(search);
  await userEvent.type(
    canvas.getByRole("searchbox", { name: "Search agents" }),
    "Bri",
  );
  await expect(agentRows()).toHaveLength(1);

  await userEvent.click(roster.getByRole("button", { name: /^Briar\b/ }));
  await userEvent.click(
    page.getByRole("button", { name: "Disconnect Briar…" }),
  );
  await userEvent.click(
    page.getByRole("button", { name: "Disconnect \u2068Briar\u2069" }),
  );

  await waitFor(async () => {
    await expect(agentRows()).toHaveLength(5);
  });
  await expect(roster.getByRole("button", { name: /^Wren\b/ })).toBeVisible();
  await expect(roster.getByRole("button", { name: /^Moss\b/ })).toBeVisible();
  await expect(
    canvas.queryByRole("searchbox", { name: "Search agents" }),
  ).toBeNull();
  await expect(
    canvas.queryByRole("button", { name: "Search agents" }),
  ).toBeNull();
  await expect(
    canvas.queryByRole("button", { name: /^Filters?\b/u }),
  ).toBeNull();
};

function FreshAgentStory(props: ComponentProps<typeof PeopleAgentsStory>) {
  const store = useStandaloneAgentAnswerWorld();
  return (
    <StandaloneAgentAnswerWorld.Provider value={store}>
      <PeopleAgentsStory {...props} />
    </StandaloneAgentAnswerWorld.Provider>
  );
}

function story(mode: string, phone = false): Story {
  return {
    args: { mode, phone },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}

export const MyAgents: Story = {
  ...story("default"),
  name: "My agents",
  args: {
    mode: "default",
    myAgentsBand: <SlotPlaceholder name="myAgentsBand" layout="block" />,
    refusals: { briar: "This server allows 5 agents for each person." },
    agentRefusalEnd: { briar: <SlotPlaceholder name="agentRefusalEnd" /> },
  },
};

export const FailedAndBlocked: Story = {
  ...story("failed-and-blocked"),
  name: "Failed and blocked agents",
  play: async ({ canvas }) => {
    await expect(
      canvas.getByRole("link", { name: `${failedAgentTask.title} failed` }),
    ).toHaveAttribute("href", failedAgentTask.href);
    await expect(canvas.getByText(failedAgentTask.reason)).toBeVisible();
    await expect(
      canvas.getByRole("link", { name: blockingAgentTask.key }),
    ).toHaveAttribute("href", blockingAgentTask.href);
    await expect(
      canvas.getByRole("button", { name: "Copy prompt" }),
    ).toBeVisible();
  },
};

export const FailedAndBlockedPhone: Story = {
  ...story("failed-and-blocked", true),
  name: "Failed and blocked agents on a phone",
  play: async ({ canvas, canvasElement, userEvent }) => {
    const summary = canvas.getByRole("button", { name: /1 task failed/u });
    await expect(summary).toBeVisible();
    await userEvent.click(summary);
    const page = within(canvasElement.ownerDocument.body);
    await expect(
      await page.findByRole("link", {
        name: `${failedAgentTask.title} failed`,
      }),
    ).toHaveAttribute("href", failedAgentTask.href);
    await expect(page.getByText(failedAgentTask.reason)).toBeVisible();
    await expect(
      page.getByRole("button", { name: "Copy prompt" }),
    ).toBeVisible();
  },
};
export const ListAndWaitingOnPhone: Story = {
  ...story("default", true),
  name: "Agent list and waiting on a phone",
};
export const TheAgentList: Story = { ...story("list"), name: "The agent list" };
export const TheAgentListPhone: Story = {
  ...story("list", true),
  name: "The agent list on a phone",
};
export const PluginSuggestedOnRow: Story = {
  ...story("plugin-row"),
  name: "Plugin suggested",
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "Suggested: add the plugin" }),
    );
    await userEvent.click(
      await page.findByRole("button", { name: "What it does" }),
    );
    const added = await page.findByText("Added it already? Start a new chat.");
    // The popover or sheet opens with a fade.
    await waitFor(() => expect(added).toBeVisible());
  },
};
export const PluginSuggestedOnRowPhone: Story = {
  ...PluginSuggestedOnRow,
  ...story("plugin-row", true),
  name: "Plugin suggested on a phone",
};
export const Roster: Story = { ...story("roster-threshold"), name: "Roster" };
export const RosterPhone: Story = {
  ...story("roster-threshold", true),
  name: "Roster on a phone",
};
export const DisconnectBelowRosterThreshold: Story = {
  ...story("roster-threshold"),
  play: disconnectBelowRosterThreshold,
};
export const DisconnectBelowRosterThresholdPhone: Story = {
  ...story("roster-threshold", true),
  play: disconnectBelowRosterThreshold,
};
export const WaitingOnYou: Story = {
  ...story("waiting"),
  name: "Waiting on you",
};
export const WaitingOnYouPhone: Story = {
  ...story("waiting", true),
  name: "Waiting on you on a phone",
};
export const RequestOnItsOwnPage: Story = {
  ...story("own-page"),
  name: "Request on its own page",
};
export const RequestOnItsOwnPagePhone: Story = {
  ...story("own-page", true),
  name: "Request on its own page on a phone",
};
export const ApprovalWithoutTaskPhone: Story = {
  ...story("approval-no-task", true),
  name: "Approval without a task on a phone",
  play: async ({ canvasElement }) => {
    const sheet = within(
      await within(canvasElement.ownerDocument.body).findByRole("dialog"),
    );
    await expect(sheet.queryByRole("button", { name: /^Approve/ })).toBeNull();
    await expect(
      sheet.getByRole("link", { name: "Open request" }),
    ).toHaveAttribute(
      "href",
      expect.stringMatching(/\?request=.*launch-note-lead$/),
    );
  },
};
export const WaitingOnAnotherPerson: Story = {
  ...story("waiting-on-another"),
  name: "Waiting on another person",
};
export const WaitingOnAnotherPersonPhone: Story = {
  ...story("waiting-on-another", true),
  name: "Waiting on another person on a phone",
};
export const Answered: Story = { ...story("answered"), name: "Answered" };
export const AnsweredPhone: Story = {
  ...story("answered", true),
  name: "Answered on a phone",
};
export const AnsweredUndo: Story = {
  ...story("answer-held"),
  name: "Answered with Undo",
};
export const AnsweredUndoPhone: Story = {
  ...story("answer-held", true),
  name: "Answered with Undo on a phone",
};
export const AgentDetails: Story = {
  ...story("details"),
  name: "Agent details",
};
export const AgentDetailsPhone: Story = {
  ...story("details", true),
  name: "Agent details on a phone",
};
export const AgentDetailsServed: Story = {
  ...story("details-served"),
  name: "Agent details from the served page",
};
export const AgentDetailsServedPhone: Story = {
  ...story("details-served", true),
  name: "Agent details from the served page on a phone",
};
export const AgentDetailsOneSignIn: Story = {
  ...story("details-one-signin"),
  name: "Agent details with one sign-in",
};
export const AgentDetailsOneSignInPhone: Story = {
  ...story("details-one-signin", true),
  name: "Agent details with one sign-in on a phone",
};
export const MyAgentsWithNoAgentsYet: Story = {
  ...story("no-agents"),
  name: "No agents yet",
  args: {
    mode: "no-agents",
    myAgentsSetupLine: (
      <SlotPlaceholder name="myAgentsSetupLine" layout="block" />
    ),
  },
};
export const MyAgentsWithNoAgentsYetPhone: Story = {
  ...story("no-agents", true),
  name: "No agents yet on a phone",
};
export const FirstAgentJoined: Story = {
  ...story("first-agent"),
  name: "First agent joined",
};
export const JoinCardReady: Story = {
  ...story("join-ready"),
  name: "Join card, no connected tool",
};
export const FirstAgentJoinedPhone: Story = {
  ...story("first-agent", true),
  name: "First agent joined on a phone",
};
export const MyAgentsInAnEmptyAccount: Story = {
  ...story("empty-account"),
  name: "Empty account",
};
export const MyAgentsInAnEmptyAccountPhone: Story = {
  ...story("empty-account", true),
  name: "Empty account on a phone",
};
const connectCard = (phone: boolean, prompt = firstSpace.prompt) => (
  <ConnectAiCard
    solo
    organization={world.org.name}
    tools={joinTools(agentServer)}
    phone={phone}
    address={`${agentServer}${routePath("my_agents")}?namespace=${world.org.slug}`}
    prompt={prompt}
    onChoose={() => undefined}
  />
);
export const NoAgentsJoinCard: Story = {
  ...story("no-agents"),
  name: "No agents yet, join card",
  args: {
    mode: "no-agents",
    connect: connectCard(
      false,
      joinTargets().find(({ id }) => id === "crew")?.prompt,
    ),
    setupCardLine: <SlotPlaceholder name="setupCardLine" />,
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByText("‹setupCardLine›")).toBeVisible();
    await expect(canvas.queryByText("or create a space yourself")).toBeNull();
  },
};
export const ConnectYourAi: Story = {
  ...story("empty-account"),
  args: { mode: "empty-account", connect: connectCard(false) },
  name: "Connect your AI",
};
export const ConnectYourAiPhone: Story = {
  ...story("empty-account", true),
  args: { mode: "empty-account", phone: true, connect: connectCard(true) },
  name: "Connect your AI on a phone",
};
export const ASpaceToJoin: Story = {
  ...story("empty-account"),
  args: {
    mode: "empty-account",
    connect: connectCard(false),
    openSpaces: world.org.name,
  },
  name: "A space to join",
};
export const ASpaceToJoinPhone: Story = {
  ...story("empty-account", true),
  args: {
    mode: "empty-account",
    phone: true,
    connect: connectCard(true),
    openSpaces: world.org.name,
  },
  name: "A space to join on a phone",
};
export const RecentlyDisconnected: Story = {
  ...story("disconnected"),
  name: "Recently disconnected",
};
export const RecentlyDisconnectedPhone: Story = {
  ...story("disconnected", true),
  name: "Recently disconnected on a phone",
};
export const ReadOnly: Story = { ...story("viewer"), name: "Read only" };
export const ReadOnlyPhone: Story = {
  ...story("viewer", true),
  name: "Read only on a phone",
};
export const ViewersAgentDetails: Story = {
  ...story("viewer-detail"),
  name: "Viewer’s agent details",
};
export const ViewersAgentDetailsPhone: Story = {
  ...story("viewer-detail", true),
  name: "Viewer’s agent details on a phone",
};
export const MyAgentsOnAPhone: Story = {
  ...story("phone", true),
  tags: ["rtl"],
  name: "My agents on a phone",
};
export const LargeTextPhone: Story = {
  ...story("default", true),
  name: "Large text on a phone",
  render: (args) => (
    <EnlargedText>
      <FreshAgentStory {...args} />
    </EnlargedText>
  ),
};
export const WorstCase: Story = { ...story("worst-case"), name: "Worst case" };
export const WorstCasePhone: Story = {
  ...story("worst-case", true),
  name: "Worst case on a phone",
};
function pagedStory(
  paged: NonNullable<Story["args"]>["paged"],
  phone = false,
): Story {
  const base = story("worst-case", phone);
  return { ...base, args: { mode: "worst-case", phone, paged } };
}

const endOfMatches = {
  loaded: 40,
  next: "end",
  filters: { status: ["Working"] },
} as const;

export const MoreAgents: Story = {
  ...pagedStory({ loaded: 8, next: "more" }),
  name: "More agents to load",
};
export const MoreAgentsPhone: Story = {
  ...pagedStory({ loaded: 8, next: "more" }, true),
  name: "More agents to load on a phone",
};
export const MoreAgentsFailed: Story = {
  ...pagedStory({ loaded: 8, next: "failed" }),
  name: "More agents couldn’t load",
};
export const MoreAgentsFailedPhone: Story = {
  ...pagedStory({ loaded: 8, next: "failed" }, true),
  name: "More agents couldn’t load on a phone",
};
export const EndOfMatches: Story = {
  ...pagedStory(endOfMatches),
  name: "End of the matching agents",
};
export const EndOfMatchesPhone: Story = {
  ...pagedStory(endOfMatches, true),
  name: "End of the matching agents on a phone",
};

export const WidgetBand: Story = {
  ...story("list"),
  name: "Widget band",
  args: { mode: "list", widgets: myAgentsWidgets },
};
export const WidgetBandPhone: Story = {
  ...story("list", true),
  name: "Widget band on a phone",
  args: { mode: "list", phone: true, widgets: myAgentsWidgets },
};
export const WidgetBandEmpty: Story = {
  ...story("no-agents"),
  name: "Widget band with nothing reported",
  args: { mode: "no-agents", widgets: emptyMyAgentsWidgets },
  play: async ({ canvas }) => {
    await expect(canvas.queryByText("Returned and failed")).toBeNull();
  },
};
export const WidgetBandEmptyPhone: Story = {
  ...story("no-agents", true),
  name: "Widget band with nothing reported on a phone",
  args: { mode: "no-agents", phone: true, widgets: emptyMyAgentsWidgets },
};

export const Loading: Story = { ...story("loading"), name: "Loading" };
export const LoadingPhone: Story = {
  ...story("loading", true),
  name: "Loading on a phone",
};
export const NotFound: Story = { ...story("not-found"), name: "Not found" };
export const NotFoundPhone: Story = {
  ...story("not-found", true),
  name: "Not found on a phone",
};
export const NoAccess: Story = { ...story("no-access"), name: "No access" };
export const NoAccessPhone: Story = {
  ...story("no-access", true),
  name: "No access on a phone",
};
export const Offline: Story = { ...story("offline"), name: "Offline" };
export const OfflinePhone: Story = {
  ...story("offline", true),
  name: "Offline on a phone",
};
export const Reconnect: Story = { ...story("reconnect"), name: "Reconnect" };
export const ReconnectPhone: Story = {
  ...story("reconnect", true),
  name: "Reconnect on a phone",
};
export const NoMatch: Story = { ...story("no-match"), name: "No match" };
export const NoMatchPhone: Story = {
  ...story("no-match", true),
  name: "No match on a phone",
};

export const OfflineCached: Story = {
  ...story("offline-cached"),
  name: "Offline cached",
};
export const OfflineCachedPhone: Story = {
  ...story("offline-cached", true),
  name: "Offline cached on a phone",
};

export const AgentsInOtherNamespaces: Story = {
  ...story("other-namespaces"),
  name: "From an organization",
};
export const AgentsInOtherNamespacesPhone: Story = {
  ...story("other-namespaces", true),
  name: "From an organization on a phone",
};
export const AgentsInOtherNamespacesFromPersonalNamespace: Story = {
  ...story("other-namespaces-personal"),
  name: "From a personal namespace",
};
export const AgentsInOtherNamespacesFromPersonalNamespacePhone: Story = {
  ...story("other-namespaces-personal", true),
  name: "From a personal namespace on a phone",
};
export const NoAgentsInOtherNamespaces: Story = {
  ...story("other-namespaces-zero"),
  name: "No agents in other namespaces",
};
export const NoAgentsInOtherNamespacesPhone: Story = {
  ...story("other-namespaces-zero", true),
  name: "No agents in other namespaces on a phone",
};

export const NoAgentsInAPersonalNamespace: Story = {
  name: "No agents yet in a personal namespace",
  render: () => <PersonalFirstSpaceStory page="agents" />,
};

export const NoAgentsInAPersonalNamespaceOnAPhone: Story = {
  name: "No agents yet in a personal namespace on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <PersonalFirstSpaceStory page="agents" phone />,
};

const launchAnswer: AgentAnswerSubject = {
  namespace: world.org.slug,
  spaceId: "crew",
  recordId: "T-52",
  agentId: "lark",
  requestId: "launch-note-lead",
  version: 1,
  operation: "answer_request",
  actorId: world.me.personal,
};
const expectedAnswer = agentAnswerKey(launchAnswer);

function HeldDeparture() {
  const store = useStandaloneAgentAnswerWorld();
  const answers = useSyncExternalStore(store.subscribe, store.read, store.read);
  const [visible, setVisible] = useState(true);
  const accepted = answers[expectedAnswer];
  return (
    <StandaloneAgentAnswerWorld.Provider value={store}>
      <nav aria-label="Preview controls">
        <Button
          onClick={() => {
            setVisible(false);
          }}
        >
          Leave My agents
        </Button>
        <Button
          onClick={() => {
            setVisible(true);
          }}
        >
          Return to My agents
        </Button>
      </nav>
      <output aria-label="Accepted answer binding">
        {accepted ? agentAnswerKey(accepted.subject) : "No accepted answer"}
      </output>
      <output aria-label="Accepted answer count">
        {Object.keys(answers).length}
      </output>
      <output aria-label="Answer deadline">
        {accepted?.until ?? "No pending answer"}
      </output>
      {visible && <PeopleAgentsStory mode="waiting" />}
    </StandaloneAgentAnswerWorld.Provider>
  );
}

export const HeldAnswerDeparture: Story = {
  name: "Held answer after leaving My agents",
  render: () => <HeldDeparture />,
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    const deadline = canvas.getByLabelText("Answer deadline");
    await expect(
      canvas.getByLabelText("Accepted answer count"),
    ).toHaveTextContent(/^0$/u);
    const dialog = within(await page.findByRole("dialog"));
    await userEvent.click(
      await dialog.findByRole("button", { name: /Lead with what’s new/u }),
    );
    const undo = await dialog.findByRole("button", { name: "Undo" });
    await waitFor(async () => {
      await expect(undo).toBeVisible();
    });
    await expect(
      canvas.getByLabelText("Accepted answer binding"),
    ).toHaveTextContent(expectedAnswer);
    await expect(
      canvas.getByLabelText("Accepted answer count"),
    ).toHaveTextContent(/^1$/u);
    const originalDeadline = deadline.textContent;
    await expect(originalDeadline).toMatch(/^\d+$/u);
    await userEvent.keyboard("{Escape}");
    await userEvent.click(
      canvas.getByRole("button", { name: "Leave My agents" }),
    );
    await waitFor(async () => {
      await expect(page.queryByRole("button", { name: "Undo" })).toBeNull();
    });
    await userEvent.click(
      canvas.getByRole("button", { name: "Return to My agents" }),
    );
    const reopenedDialog = within(await page.findByRole("dialog"));
    const reopenedUndo = await reopenedDialog.findByRole("button", {
      name: "Undo",
    });
    await waitFor(async () => {
      await expect(reopenedUndo).toBeVisible();
    });
    await expect(deadline).toHaveTextContent(originalDeadline);
    await userEvent.keyboard("{Escape}");
    await userEvent.click(
      canvas.getByRole("button", { name: "Leave My agents" }),
    );
    await waitFor(
      async () => {
        await expect(deadline).toHaveTextContent("No pending answer");
      },
      { timeout: 12_000 },
    );
    await userEvent.click(
      canvas.getByRole("button", { name: "Return to My agents" }),
    );
    await expect(page.queryByRole("button", { name: "Undo" })).toBeNull();
    await expect(
      await canvas.findByText("Answered Lead with what’s new"),
    ).toBeVisible();
    await expect(
      canvas.getByLabelText("Accepted answer binding"),
    ).toHaveTextContent(expectedAnswer);
    await expect(
      canvas.getByLabelText("Accepted answer count"),
    ).toHaveTextContent(/^1$/u);
  },
};

export const UndoFreshAnswer: Story = {
  ...WaitingOnYou,
  name: "Undo a fresh answer",
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    const dialog = within(await page.findByRole("dialog"));
    await userEvent.click(
      await dialog.findByRole("button", { name: /Lead with what’s new/u }),
    );
    await userEvent.click(await dialog.findByRole("button", { name: "Undo" }));
    await expect(
      await dialog.findByRole("button", { name: /Lead with what’s new/u }),
    ).toBeVisible();
  },
};

export const JoinWithoutBulkPhone: Story = {
  ...story("join-without-bulk", true),
  name: "Join without bulk disconnect on a phone",
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      canvas.getByRole("button", { name: "More agent actions" }),
    );
    await expect(
      page.queryByRole("menuitem", { name: /Disconnect all/u }),
    ).toBeNull();
    await userEvent.click(
      await page.findByRole("menuitem", { name: "Add an agent" }),
    );
    await expect(
      await page.findByRole("button", { name: /^Copy$/u }),
    ).toBeVisible();
  },
};

export const HeldFixtureCanUndo: Story = {
  ...AnsweredUndo,
  name: "Undo the held fixture",
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    const dialog = within(await page.findByRole("dialog"));
    await userEvent.click(await dialog.findByRole("button", { name: "Undo" }));
    await expect(
      await dialog.findByRole("button", { name: /Lead with what’s new/u }),
    ).toBeVisible();
  },
};

export const AgentsNoneYet: Story = {
  ...story("none-yet"),
  name: "None yet (tool picker)",
  args: { mode: "none-yet", phone: false },
};

export const AgentsNoneYetPhone: Story = {
  ...story("none-yet", true),
  name: "None yet (tool picker) on a phone",
  args: { mode: "none-yet", phone: true },
};

export const AgentsOne: Story = {
  ...story("default"),
  name: "One agent, working",
  args: {
    mode: "default",
    phone: false,
    linked: {
      records: [singleWorkingAgent],
      writable: true,
      onNavigate: () => undefined,
      onOpenAgent: () => undefined,
    },
  },
};

export const AgentsOnePhone: Story = {
  ...story("default", true),
  name: "One agent, working on a phone",
  args: {
    mode: "default",
    phone: true,
    linked: {
      records: [singleWorkingAgent],
      writable: true,
      onNavigate: () => undefined,
      onOpenAgent: () => undefined,
    },
  },
};

export const AgentsOneNew: Story = {
  ...story("default"),
  name: "One agent, just joined",
  args: {
    mode: "default",
    phone: false,
    linked: {
      records: [singleNewAgent],
      writable: true,
      onNavigate: () => undefined,
      onOpenAgent: () => undefined,
    },
  },
};

export const AgentsOneNewPhone: Story = {
  ...story("default", true),
  name: "One agent, just joined on a phone",
  args: {
    mode: "default",
    phone: true,
    linked: {
      records: [singleNewAgent],
      writable: true,
      onNavigate: () => undefined,
      onOpenAgent: () => undefined,
    },
  },
};

export const AgentsOneIdle: Story = {
  ...story("default"),
  name: "One agent, idle with finished",
  args: {
    mode: "default",
    phone: false,
    linked: {
      records: [singleIdleAgent],
      writable: true,
      onNavigate: () => undefined,
      onOpenAgent: () => undefined,
    },
  },
};

export const AgentsOneNeedsSignIn: Story = {
  ...story("default"),
  name: "One agent, needs sign-in",
  args: {
    mode: "default",
    phone: false,
    linked: {
      records: [singleNeedsSignInAgent],
      writable: true,
      onNavigate: () => undefined,
      onOpenAgent: () => undefined,
    },
  },
};

export const AgentsOneLongNames: Story = {
  ...story("default"),
  name: "One agent, long names",
  args: {
    mode: "default",
    phone: false,
    linked: {
      records: [singleLongAgent],
      writable: true,
      onNavigate: () => undefined,
      onOpenAgent: () => undefined,
    },
  },
};

export const AgentsOne200TextPhone: Story = {
  ...story("default", true),
  name: "One agent, 200% text on a phone",
  args: {
    mode: "default",
    phone: true,
    linked: {
      records: [singleWorkingAgent],
      writable: true,
      onNavigate: () => undefined,
      onOpenAgent: () => undefined,
    },
  },
  render: (args) => (
    <EnlargedText>
      <FreshAgentStory {...args} />
    </EnlargedText>
  ),
};
