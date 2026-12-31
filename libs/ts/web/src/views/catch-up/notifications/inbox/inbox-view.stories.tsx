import { SlotPlaceholder } from "@lorebay/ui/slot-placeholder";
import { useState } from "react";
import { expect, waitFor, within } from "storybook/test";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { EnlargedText, rightToLeft, world } from "@lorebay/ui/story-data";
import {
  serverTaskResults,
  type InboxStoryState,
} from "../../../../sample/inbox";
import {
  otherAgentUpdateActivity,
  otherAgentUpdateTitle,
  relayedAnswerActivity,
  relayedAnswerId,
  relayedTakenBackVerdictActivity,
  relayedTakenBackVerdictId,
  taskQuestionAskers,
  taskRequestActivities,
} from "../../../../sample/inbox-served";
import { InboxStory, OwnAgentInboxStory } from "../../../../sample/inbox-story";
import { readToEnd } from "../../../../sample/story-read-first";

const meta = {
  title: "Catch-up/Notifications/Inbox",
  component: InboxStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof InboxStory>;
export default meta;
type Story = StoryObj<typeof meta>;

function scenario(state: InboxStoryState, phone = false, name?: string): Story {
  return {
    name,
    args: { state, phone },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}

export const All: Story = {
  tags: ["rtl"],
  ...scenario("all"),
  args: {
    state: "all",
    phone: false,
    notificationGroups: { choice: "security", label: "‹notificationGroups›" },
  },
  name: "The All tab",
  play: async ({ canvas }) => {
    for (const name of [
      "Space · Priya Nair added you to Customer research · Unread · 1 h",
      "Result · Harbor delivered Crew FAQ and emails · Unread · 12 min",
      "Goal · Crew launch is off track · 6 h",
      "Space · Dana Brooks left: Q4 customer stories and 2 requests passed to you · 1 d",
    ])
      await expect(canvas.getByRole("button", { name })).toBeInTheDocument();
  },
};

export const AllPhone = {
  tags: ["rtl"],
  ...scenario("all", true),
  name: "The All tab on a phone",
};

export const AllLargeTextPhone: Story = {
  ...scenario("all", true),
  name: "The All tab large text on a phone",
  render: (args) => (
    <EnlargedText>
      <InboxStory {...args} />
    </EnlargedText>
  ),
};

export const AllRead = {
  ...scenario("all-read"),
  name: "All · after Mark all read",
};

export const AllReadPhone = {
  ...scenario("all-read", true),
  name: "All · after Mark all read · phone",
};

export const AllServerUpdates: Story = {
  ...scenario("all-server"),
  name: "All · server updates",
  play: async ({ args, canvas }) => {
    await expect(
      canvas.getAllByRole("button", {
        name: /^Result · .* · .* delivered a result · /,
      }),
    ).toHaveLength(2);
    for (const { title, taskActivity } of serverTaskResults) {
      if (!title || !taskActivity) throw new Error("Expected a titled result");
      const button = canvas.getByRole("button", {
        name: (name) =>
          name.startsWith(`Result · ${title} · ${taskActivity} · `),
      });
      const row = button.closest("li");
      if (!row) throw new Error("Expected a result row");
      const headline = within(row).getByText(title, {
        exact: true,
        selector: "strong",
      });
      await expect(headline).toBeVisible();
      if (!args.phone) {
        await expect(
          within(row).getByText(
            (_, element) => element?.textContent === taskActivity,
            {
              selector: '[aria-hidden="true"] span',
            },
          ),
        ).toBeVisible();
      }
    }
  },
};

export const AllServerUpdatesPhone = {
  ...AllServerUpdates,
  ...scenario("all-server", true),
  name: "All · server updates · phone",
};

export const AllOtherAgent: Story = {
  ...scenario("all-server"),
  name: "All · another person's agent",
  args: { state: "all-server", served: [otherAgentUpdateActivity()] },
  play: async ({ canvas }) => {
    const row = canvas
      .getByText(otherAgentUpdateTitle, { selector: "strong", exact: true })
      .closest("li");
    if (!row) throw new Error("Expected a result row");
    const { sponsor, agent } = taskQuestionAskers;
    await expect(
      within(row).getByTitle(
        (text) =>
          text.replace(/[\u2068\u2069]/gu, "") === `${sponsor}'s ${agent}`,
      ),
    ).toBeVisible();
  },
};

export const AllOtherAgentPhone: Story = {
  ...AllOtherAgent,
  ...scenario("all-server", true),
  name: "All · another person's agent · phone",
  args: { ...AllOtherAgent.args, phone: true },
};

const taskRequests = taskRequestActivities();

export const AllTaskRequests: Story = {
  ...scenario("all-server"),
  name: "All · requests from a task",
  args: { state: "all-server", served: taskRequests },
  play: async ({ canvas, canvasElement, userEvent }) => {
    const unisolate = (text: string) => text.replace(/[\u2068\u2069]/gu, "");
    for (const item of taskRequests) {
      const question = item.request?.question;
      if (!question) throw new Error("Expected a request question");
      const actorLabel = item.actor ? unisolate(item.actor) : undefined;
      const button = canvasElement.querySelector<HTMLButtonElement>(
        `[data-all-row="${item.id}"]`,
      );
      if (!button) throw new Error(`Expected row for ${item.id}`);
      const row = button.closest("li");
      if (!row) throw new Error("Expected a request row");
      const view = within(row);
      await expect(
        view.getByText(
          (_, element) =>
            element?.tagName === "STRONG" &&
            unisolate(element.textContent) === question,
        ),
      ).toBeVisible();
      if (actorLabel) {
        await expect(unisolate(button.textContent)).toContain(actorLabel);
      }
      const statusEl = row.querySelector<HTMLElement>("[data-row-status]");
      await expect(statusEl).toBeVisible();
      const statusText = unisolate(statusEl?.textContent ?? "").trim();
      if (item.receipt?.verb === "Approved") {
        await expect(statusText).toBe("Approved");
      } else if (item.receipt?.verb === "Declined") {
        await expect(statusText).toBe("Taken back");
      } else if (item.waiting) {
        await expect(statusText).toBe("Waiting on you");
      }
    }
    const declineItem = taskRequests.find(
      (item) => item.receipt?.verb === "Declined",
    );
    if (!declineItem) throw new Error("Expected a declined request");
    const decline = canvasElement.querySelector<HTMLButtonElement>(
      `[data-all-row="${declineItem.id}"]`,
    );
    if (!decline) throw new Error("Expected declined row button");
    await userEvent.click(decline);
    const pane =
      canvas.queryByRole("region", { name: "Selected record" }) ??
      (await within(canvasElement.ownerDocument.body).findByRole("dialog"));
    const receipt = within(pane).getByText(
      (_, element) =>
        !!element?.textContent &&
        unisolate(element.textContent) ===
          `${world.me.name} declined v1 · wrong approach · taken back by ${world.me.name} (Not me)`,
    );
    await waitFor(async () => {
      await expect(receipt).toBeVisible();
    });
  },
};

export const AllTaskRequestsPhone: Story = {
  ...scenario("all-server", true),
  name: "All · requests from a task · phone",
  args: { ...AllTaskRequests.args, phone: true },
  play: async ({ canvasElement, userEvent }) => {
    const unisolate = (text: string) => text.replace(/[\u2068\u2069]/gu, "");
    const hasVisibleReference = (root: HTMLElement, text: string) =>
      within(root)
        .queryAllByText(text, { exact: false })
        .some((el) => el.checkVisibility());
    for (const item of taskRequests) {
      const question = item.request?.question;
      if (!question) throw new Error("Expected a request question");
      const expectedLine =
        item.request?.kind === "Review" && !item.request.target.objectKey
          ? "2 Knowledge changes"
          : taskQuestionAskers.title;
      const button = canvasElement.querySelector<HTMLButtonElement>(
        `[data-all-row="${item.id}"]`,
      );
      if (!button) throw new Error(`Expected row for ${item.id}`);
      const row = button.closest("li");
      if (!row) throw new Error("Expected a request row");
      const view = within(row);
      await expect(
        view.getByText(
          (_, element) =>
            element?.tagName === "STRONG" &&
            unisolate(element.textContent) === question,
        ),
      ).toBeVisible();
      const statusEl = row.querySelector<HTMLElement>("[data-row-status]");
      await expect(statusEl).toBeVisible();
      if (item.receipt?.verb === "Approved") {
        await expect(statusEl).toHaveTextContent("Approved");
      } else if (item.receipt?.verb === "Declined") {
        await expect(statusEl).toHaveTextContent(/Taken back/i);
      } else if (item.waiting) {
        await expect(statusEl).toHaveAccessibleName("Waiting on you");
      }
      await userEvent.click(button);
      const record = await within(canvasElement.ownerDocument.body).findByRole(
        "dialog",
      );
      const recordView = within(record);
      if (!hasVisibleReference(record, expectedLine)) {
        const seeDetails = recordView.getByRole("button", {
          name: "See details",
        });
        await userEvent.click(seeDetails);
        const sheet = await within(canvasElement.ownerDocument.body).findByRole(
          "dialog",
          { name: "See details" },
        );
        await expect(
          within(sheet)
            .getAllByText(expectedLine, { exact: false })
            .find((el) => el.checkVisibility()),
        ).toBeVisible();
        await userEvent.keyboard("{Escape}");
      }
      await userEvent.keyboard("{Escape}");
    }
    const declineItem = taskRequests.find(
      (item) => item.receipt?.verb === "Declined",
    );
    if (!declineItem) throw new Error("Expected a declined request");
    const decline = canvasElement.querySelector<HTMLButtonElement>(
      `[data-all-row="${declineItem.id}"]`,
    );
    if (!decline) throw new Error("Expected declined row button");
    await userEvent.click(decline);
    const pane = await within(canvasElement.ownerDocument.body).findByRole(
      "dialog",
    );
    const receipt = within(pane).getByText(
      (_, element) =>
        !!element?.textContent &&
        unisolate(element.textContent) ===
          `${world.me.name} declined v1 · wrong approach · taken back by ${world.me.name} (Not me)`,
    );
    await waitFor(async () => {
      await expect(receipt).toBeVisible();
    });
  },
};

export const InYourName = {
  ...scenario("in-your-name"),
  name: "All · In your name",
};

export const InYourNamePhone = {
  ...scenario("in-your-name", true),
  name: "All · In your name · phone",
};

export const ServedRelayedAnswer: Story = {
  args: {
    state: "all",
    served: [relayedAnswerActivity()],
    initialRequest: relayedAnswerId,
  },
  name: "All · a relayed answer, as served",
  play: async ({ canvas }) => {
    await expect(
      canvas.getAllByText(
        new RegExp(
          `\u2068${world.me.name}\u2069 said “\u2068Send it Tuesday, before the webinar`,
        ),
      ),
    ).not.toHaveLength(0);
    await expect(
      canvas.getAllByText(
        /in chat, relayed by Lark \(Claude\), which raised R-58/,
        { normalizer: (text) => text.replace(/[\u2068\u2069]/gu, "") },
      ),
    ).not.toHaveLength(0);
    await expect(canvas.queryByText(/you said/i)).toBeNull();
  },
};

export const ServedRelayedAnswerPhone: Story = {
  ...ServedRelayedAnswer,
  args: { ...ServedRelayedAnswer.args, phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  name: "All · a relayed answer, as served · phone",
};

export const ServedTakenBackVerdict: Story = {
  args: {
    state: "all",
    served: [relayedTakenBackVerdictActivity()],
    initialRequest: relayedTakenBackVerdictId,
  },
  name: "All · a taken-back relayed verdict, as served",
  play: async ({ canvas, canvasElement }) => {
    const body = within(canvasElement.ownerDocument.body);
    const pane =
      canvas.queryByRole("region", { name: "Selected record" }) ??
      (await body.findByRole("dialog"));
    await expect(
      within(pane).getAllByText(
        new RegExp(`taken back by ${world.me.name}`, "i"),
      ),
    ).toHaveLength(1);
    await expect(
      within(pane).getByText(
        new RegExp(
          `\u2068${world.me.name}\u2069 said “\u2068The tone is right, ship it`,
        ),
      ),
    ).toBeVisible();
  },
};

export const ServedTakenBackVerdictPhone: Story = {
  ...ServedTakenBackVerdict,
  args: { ...ServedTakenBackVerdict.args, phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  name: "All · a taken-back relayed verdict, as served · phone",
};

export const AllFiltered = {
  ...scenario("all-filtered"),
  name: "All · filtered",
};

export const AllFilteredPhone = {
  ...scenario("all-filtered", true),
  name: "All · filtered · phone",
};

export const AllEmpty = {
  tags: ["rtl"],
  ...scenario("all-empty"),
  name: "All · Nothing here yet",
};

export const AllEmptyPhone = {
  tags: ["rtl"],
  ...scenario("all-empty", true),
  name: "All · Nothing here yet · phone",
};

export const LostSpace = {
  ...scenario("lost-space"),
  name: "All · lost access to a space",
};

export const LostSpacePhone = {
  ...scenario("lost-space", true),
  name: "All · lost access to a space · phone",
};

export const OlderLoading = {
  ...scenario("older-loading"),
  name: "All · Older loading",
};

export const OlderLoadingPhone = {
  ...scenario("older-loading", true),
  name: "All · Older loading · phone",
};

export const OlderError = {
  ...scenario("older-error"),
  name: "All · Older failed",
};

export const OlderErrorPhone = {
  ...scenario("older-error", true),
  name: "All · Older failed · phone",
};

export const Loading = { ...scenario("loading"), name: "Loading Inbox" };

export const LoadingPhone = {
  ...scenario("loading", true),
  name: "Loading Inbox · phone",
};

export const ListError = {
  ...scenario("list-error"),
  name: "Inbox failed to load",
};

export const ListErrorPhone = {
  ...scenario("list-error", true),
  name: "Inbox failed to load · phone",
};

export const FilterError = {
  ...scenario("filter-error"),
  name: "Filter failed to load",
};

export const FilterErrorPhone = {
  ...scenario("filter-error", true),
  name: "Filter failed to load · phone",
};

export const Offline = {
  ...scenario("offline"),
  name: "Offline · picks held",
};

export const OfflinePhone = {
  ...scenario("offline", true),
  name: "Offline · picks held · phone",
};

export const NoAccess = {
  ...scenario("no-access"),
  name: "No Inbox access",
};

export const NoAccessPhone = {
  ...scenario("no-access", true),
  name: "No Inbox access · phone",
};

export const WorstCase = { ...scenario("worst-case"), name: "Worst case" };

export const WorstCasePhone = {
  ...scenario("worst-case", true),
  name: "Worst case · phone",
};

export const SpaceSwitcher = {
  ...scenario("space-switcher"),
  name: "Shell · space switcher",
};

export const SpaceSwitcherPhone = {
  ...scenario("space-switcher", true),
  name: "Shell · space switcher · phone",
};

export const Search = {
  ...scenario("search"),
  name: "Shell · search by key",
};

export const SearchPhone = {
  ...scenario("search", true),
  name: "Shell · search by key · phone",
};

export const SearchEmpty = {
  ...scenario("search-empty"),
  name: "Shell · no search matches",
};

export const SearchEmptyPhone = {
  ...scenario("search-empty", true),
  name: "Shell · no search matches · phone",
};

export const Shortcuts = {
  ...scenario("shortcuts"),
  name: "Shell · shortcuts on",
};

export const ShortcutsPhone = {
  ...scenario("shortcuts", true),
  name: "Shell · shortcuts on · phone",
};

export const ShortcutsOff = {
  ...scenario("shortcuts-off"),
  name: "Shell · shortcuts off",
};

export const ShortcutsOffPhone = {
  ...scenario("shortcuts-off", true),
  name: "Shell · shortcuts off · phone",
};

export const ReadOnly = {
  ...scenario("read-only"),
  name: "Read-only space",
};

export const ReadOnlyPhone = {
  ...scenario("read-only", true),
  name: "Read-only space · phone",
};

export const SearchNames = {
  ...scenario("search-names"),
  name: "Shell · search by name",
};

export const SearchNamesPhone = {
  ...scenario("search-names", true),
  name: "Shell · search by name · phone",
};

export const FiltersPhone: Story = {
  ...scenario("all", true),
  name: "Filters on a phone",
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(canvas.getByRole("button", { name: "Display" }));
    const sheet = within(await page.findByRole("dialog", { name: "Display" }));
    await expect(
      sheet.getByRole("button", { name: "Mark all as read" }),
    ).toBeVisible();
    await userEvent.click(sheet.getByRole("button", { name: /^Kind /u }));
    await userEvent.click(
      await sheet.findByRole("radio", { name: "Security" }),
    );
    await userEvent.click(sheet.getByRole("button", { name: "Done" }));
    await expect(
      await canvas.findByText("Sign-in from a new browser"),
    ).toBeVisible();
    await expect(
      canvas.queryByText("Crew FAQ and emails"),
    ).not.toBeInTheDocument();
    await userEvent.click(
      canvas.getByRole("button", { name: "Display (filters or options on)" }),
    );
    const current = within(
      await page.findByRole("dialog", { name: "Display" }),
    );
    await expect(
      current.getByRole("button", { name: /^Kind /u }),
    ).toHaveTextContent("Security");
  },
};

function MarkThroughInbox({ state = "all" }: { state?: InboxStoryState }) {
  const [boundary, setBoundary] = useState<string>();
  return (
    <>
      <InboxStory
        state={state}
        onMarkThrough={({ namespaceId, id }) => {
          setBoundary(`${namespaceId} · ${id}`);
        }}
      />
      <output aria-label="Read through">{boundary}</output>
    </>
  );
}

function readButtons(
  canvas: Parameters<NonNullable<Story["play"]>>[0]["canvas"],
  title: RegExp,
) {
  const row = canvas.getByRole("button", { name: title }).closest("li");
  if (!row) throw new Error("Missing Inbox update row");
  return within(row);
}

export const MarkAllRead: Story = {
  ...scenario("all"),
  name: "Mark all Inbox updates read in Oldest first",
  render: () => <MarkThroughInbox />,
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    const latest = /Result · .*Crew FAQ and emails/i;
    const mark = readButtons(canvas, latest).getByRole("button", {
      name: "Mark as read",
    });
    mark.focus();
    await expect(mark).toHaveFocus();
    await userEvent.keyboard("{Enter}");
    await expect(
      readButtons(canvas, latest).getByRole("button", {
        name: "Mark as unread",
      }),
    ).toBeInTheDocument();
    await userEvent.click(canvas.getByRole("button", { name: "Display" }));
    const menu = within(await page.findByRole("menu", { name: "Display" }));
    await userEvent.click(menu.getByRole("menuitem", { name: /^Sort /u }));
    await userEvent.click(
      await menu.findByRole("menuitemradio", { name: "Oldest first" }),
    );
    await expect(
      menu.getByRole("menuitem", { name: /^Sort /u }),
    ).toHaveTextContent("Oldest first");
    await userEvent.click(
      menu.getByRole("menuitem", { name: "Mark all as read" }),
    );
    await expect(canvas.getByLabelText("Read through")).toHaveTextContent(
      /^rowanfield · result$/,
    );
    await expect(
      readButtons(canvas, /Security · .*sign-in from a new browser/i).getByRole(
        "button",
        { name: "Mark as unread" },
      ),
    ).toBeInTheDocument();
  },
};

export const MarkOlderWindowRead: Story = {
  ...scenario("all"),
  name: "Mark a filtered older Inbox window read",
  render: () => <MarkThroughInbox />,
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(canvas.getByRole("button", { name: "Display" }));
    const menu = within(await page.findByRole("menu", { name: "Display" }));
    await userEvent.click(menu.getByRole("menuitem", { name: /^Kind /u }));
    await userEvent.click(
      await menu.findByRole("menuitemradio", { name: "Security" }),
    );
    await userEvent.click(
      menu.getByRole("menuitem", { name: "Mark all as read" }),
    );
    await expect(canvas.getByLabelText("Read through")).toHaveTextContent(
      /^rowanfield · security$/,
    );
    await userEvent.click(canvas.getByRole("button", { name: /Display/i }));
    const reopened = within(await page.findByRole("menu", { name: "Display" }));
    await userEvent.click(reopened.getByRole("menuitem", { name: /^Kind /u }));
    await userEvent.click(
      await reopened.findByRole("menuitemradio", { name: "All" }),
    );
    await expect(
      canvas.getByRole("button", { name: /Result · .*Crew FAQ and emails/i }),
    ).toHaveAccessibleName(/Unread/);
    await expect(
      canvas.getByRole("button", {
        name: /Security · .*sign-in from a new browser/i,
      }),
    ).not.toHaveAccessibleName(/Unread/);
  },
};

export const RelayedUpdateRead: Story = {
  ...scenario("in-your-name"),
  name: "Read an update relayed in your name",
  render: () => <MarkThroughInbox state="in-your-name" />,
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    const relayed =
      /Should the launch email include the Crew FAQ\?.*Lark.*Answered/i;
    const row = () => canvas.getByRole("button", { name: relayed });
    async function openDisplay() {
      const btn = canvas.getByRole("button", { name: /Display/i });
      await userEvent.click(btn);
      return within(await page.findByRole("menu", { name: "Display" }));
    }
    async function filter(option: string) {
      const menu = await openDisplay();
      await userEvent.click(menu.getByRole("menuitem", { name: /^Kind /u }));
      await userEvent.click(
        await menu.findByRole("menuitemradio", { name: option }),
      );
      await userEvent.keyboard("{Escape}");
    }
    async function toggleRead(label: string) {
      const control = readButtons(canvas, relayed).getByRole("button", {
        name: label,
      });
      control.focus();
      await expect(control).toHaveFocus();
      await userEvent.keyboard("{Enter}");
    }
    await expect(row()).toHaveAccessibleName(/Unread/);
    await expect(row().closest("li")).toHaveAttribute("data-unread", "true");
    let menu = await openDisplay();
    const unreadSwitch = menu.getByRole("menuitemcheckbox", {
      name: "Unread only",
    });
    await userEvent.click(unreadSwitch);
    await expect(unreadSwitch).toHaveAttribute("aria-checked", "true");
    await userEvent.keyboard("{Escape}");
    await expect(row()).toHaveAccessibleName(/Unread/);
    await toggleRead("Mark as read");
    await expect(
      canvas.queryByRole("button", { name: relayed }),
    ).not.toBeInTheDocument();
    menu = await openDisplay();
    await userEvent.click(
      menu.getByRole("menuitemcheckbox", { name: "Unread only" }),
    );
    await userEvent.keyboard("{Escape}");
    await expect(row()).not.toHaveAccessibleName(/Unread/);
    await toggleRead("Mark as unread");
    await expect(row()).toHaveAccessibleName(/Unread/);

    await filter("Security");
    menu = await openDisplay();
    await userEvent.click(
      menu.getByRole("menuitem", { name: "Mark all as read" }),
    );
    await expect(canvas.getByLabelText("Read through")).toHaveTextContent(
      /^rowanfield · security$/,
    );
    await filter("All");
    await expect(row()).toHaveAccessibleName(/Unread/);
    await filter("Requests");
    menu = await openDisplay();
    await userEvent.click(
      menu.getByRole("menuitem", { name: "Mark all as read" }),
    );
    await expect(canvas.getByLabelText("Read through")).toHaveTextContent(
      /^rowanfield · R-29$/,
    );
    await expect(row()).not.toHaveAccessibleName(/Unread/);
    await expect(row().closest("li")).not.toHaveAttribute("data-unread");
  },
};

type ProductRequest = Parameters<typeof OwnAgentInboxStory>[0];

function productRequest(name: string, props: ProductRequest): Story {
  return {
    ...scenario("default", props.phone, name),
    render: () => <OwnAgentInboxStory {...props} />,
  };
}

export const ProductRequestOpen: Story = {
  ...productRequest("Your agent's product request", {
    kind: "one",
    inboxPaneDetails: (
      <SlotPlaceholder name="inboxPaneDetails" layout="block" />
    ),
  }),
  name: "Your agent's product request",
};
export const ProductRequestPhone: Story = {
  ...productRequest("Your agent's product request on a phone", {
    kind: "one",
    phone: true,
  }),
  name: "Your agent's product request on a phone",
};
export const ProductRequestThree: Story = {
  ...productRequest("Three launch items", {
    kind: "three",
  }),
  name: "Three launch items",
};
export const ProductRequestThreePhone: Story = {
  ...productRequest("Three launch items on a phone", {
    kind: "three",
    phone: true,
  }),
  name: "Three launch items on a phone",
};
export const ProductRequestTwelve: Story = {
  ...productRequest("Twelve launch items", {
    kind: "twelve",
  }),
  name: "Twelve launch items",
};
export const ProductRequestTwelvePhone: Story = {
  ...productRequest("Twelve launch items on a phone", {
    kind: "twelve",
    phone: true,
  }),
  name: "Twelve launch items on a phone",
};
export const ProductRequestCreate: Story = {
  ...productRequest("Your agent's product request that makes something", {
    kind: "create",
  }),
  name: "Your agent's product request that makes something",
};
export const ProductRequestCreatePhone: Story = {
  ...productRequest("Create Launch notes on a phone", {
    kind: "create",
    phone: true,
  }),
  name: "Create Launch notes on a phone",
};
export const ProductRequestHeld: Story = {
  ...productRequest("Your agent's product request on hold", {
    kind: "three",
    landed: "held",
  }),
  name: "Your agent's product request on hold",
};
export const ProductRequestHeldPhone: Story = {
  ...productRequest("Product request on hold on a phone", {
    kind: "three",
    landed: "held",
    phone: true,
  }),
  name: "Product request on hold on a phone",
};
export const ProductRequestRefused: Story = {
  ...productRequest("Your agent's product request refused", {
    kind: "three",
    refuseFirstApproval: true,
  }),
  name: "Your agent's product request refused",
  play: async ({ canvas, userEvent }) => {
    await readToEnd(canvas);
    const approve = await canvas.findByRole("button", { name: /approve.*3/i });
    await userEvent.click(approve);
    const errors = await canvas.findAllByText(/This request is still open/);
    await expect(errors.some((error) => error.closest('[role="alert"]'))).toBe(
      true,
    );
    await expect(approve).toBeEnabled();
  },
};
export const ProductRequestRefusedPhone: Story = {
  ...ProductRequestRefused,
  ...productRequest("Product request refused on a phone", {
    kind: "three",
    refuseFirstApproval: true,
    phone: true,
  }),
};
export const ProductRequestDeclined: Story = {
  ...productRequest("Your agent's product request declined", {
    kind: "one",
    state: "declined",
  }),
  name: "Your agent's product request declined",
};
export const ProductRequestDeclinedPhone: Story = {
  ...productRequest("Product request declined on a phone", {
    kind: "one",
    state: "declined",
    phone: true,
  }),
  name: "Product request declined on a phone",
};
export const ProductCreationDeclined: Story = {
  ...productRequest("Launch notes creation declined", {
    kind: "create",
    state: "declined",
  }),
  name: "Launch notes creation declined",
};
export const ProductCreationDeclinedPhone: Story = {
  ...productRequest("Launch notes creation declined on a phone", {
    kind: "create",
    state: "declined",
    phone: true,
  }),
  name: "Launch notes creation declined on a phone",
};
export const ProductRequestWithdrawn: Story = {
  ...productRequest("Your agent's product request withdrawn", {
    kind: "one",
    state: "withdrawn",
  }),
  name: "Your agent's product request withdrawn",
};
export const ProductRequestWithdrawnPhone: Story = {
  ...productRequest("Product request withdrawn on a phone", {
    kind: "one",
    state: "withdrawn",
    phone: true,
  }),
  name: "Product request withdrawn on a phone",
};
export const ProductCreationWithdrawn: Story = {
  ...productRequest("Launch notes request withdrawn", {
    kind: "create",
    state: "withdrawn",
  }),
  name: "Launch notes request withdrawn",
};
export const ProductCreationWithdrawnPhone: Story = {
  ...productRequest("Launch notes request withdrawn on a phone", {
    kind: "create",
    state: "withdrawn",
    phone: true,
  }),
  name: "Launch notes request withdrawn on a phone",
};
export const ProductRequestDecided: Story = {
  ...productRequest("Your agent's product request already decided", {
    kind: "one",
    state: "decided",
  }),
  name: "Your agent's product request already decided",
};
export const ProductRequestDecidedPhone: Story = {
  ...productRequest("Product request already decided on a phone", {
    kind: "one",
    state: "decided",
    phone: true,
  }),
  name: "Product request already decided on a phone",
};
export const ProductRequestThreeDecided: Story = {
  ...productRequest("Three launch items shared", {
    kind: "three",
    state: "decided",
  }),
  name: "Three launch items shared",
};
export const ProductRequestThreeDecidedPhone: Story = {
  ...productRequest("Three launch items shared on a phone", {
    kind: "three",
    state: "decided",
    phone: true,
  }),
  name: "Three launch items shared on a phone",
};
export const ProductCreationDecided: Story = {
  ...productRequest("Launch notes created", {
    kind: "create",
    state: "decided",
  }),
  name: "Launch notes created",
};
export const ProductCreationDecidedPhone: Story = {
  ...productRequest("Launch notes created on a phone", {
    kind: "create",
    state: "decided",
    phone: true,
  }),
  name: "Launch notes created on a phone",
};
export const ProductRequestUnavailable: Story = {
  ...productRequest("Your agent's product request you can't decide here", {
    kind: "one",
    landed: "unavailable",
  }),
  name: "Your agent's product request you can't decide here",
};
export const ProductRequestUnavailablePhone: Story = {
  ...productRequest("Namespace held on a phone", {
    kind: "one",
    landed: "unavailable",
    phone: true,
  }),
  name: "Namespace held on a phone",
};
export const ProductRequestOffline: Story = {
  ...productRequest("Product request offline", {
    kind: "one",
    landed: "offline",
  }),
  name: "Product request offline",
};
export const ProductRequestOfflinePhone: Story = {
  ...productRequest("Product request offline on a phone", {
    kind: "one",
    landed: "offline",
    phone: true,
  }),
  name: "Product request offline on a phone",
};
export const ProductRequestReadOnly: Story = {
  ...productRequest("Read-only product request", {
    kind: "one",
    landed: "read-only",
  }),
  name: "Read-only product request",
};
export const ProductRequestReadOnlyPhone: Story = {
  ...productRequest("Read-only product request on a phone", {
    kind: "one",
    landed: "read-only",
    phone: true,
  }),
  name: "Read-only product request on a phone",
};
export const ProductRequestElsewhere: Story = {
  ...productRequest("Your agent's product request answered elsewhere", {
    kind: "one",
    landed: "elsewhere",
  }),
  name: "Your agent's product request answered elsewhere",
};
export const ProductRequestElsewherePhone: Story = {
  ...productRequest("Product request answered elsewhere on a phone", {
    kind: "one",
    landed: "elsewhere",
    phone: true,
  }),
  name: "Product request answered elsewhere on a phone",
};
export const ProductRequestNotRecorded: Story = {
  ...productRequest("Your agent's product decision not recorded", {
    kind: "one",
    landed: "error",
  }),
  name: "Your agent's product decision not recorded",
};
export const ProductRequestNotRecordedPhone: Story = {
  ...productRequest("Product decision not recorded on a phone", {
    kind: "one",
    landed: "error",
    phone: true,
  }),
  name: "Product decision not recorded on a phone",
};
export const ProductRequestsGrouped: Story = {
  ...productRequest("Your agent's grouped product requests", {
    kind: "one",
    landed: "grouped",
  }),
  name: "Your agent's grouped product requests",
};
export const ProductRequestsGroupedPhone: Story = {
  ...productRequest("Grouped product requests on a phone", {
    kind: "one",
    landed: "grouped",
    phone: true,
  }),
  name: "Grouped product requests on a phone",
};

export const CreatesLaunchSpace: Story = {
  ...ProductRequestCreate,
  name: "Approve a space for launch notes",
  play: async ({ canvas, userEvent }) => {
    await readToEnd(canvas);
    await userEvent.click(
      await canvas.findByRole("button", {
        name: /Approve: Create Launch notes/,
      }),
    );
    await expect(
      await canvas.findByRole("heading", { name: "Launch notes" }),
    ).toBeVisible();
    await expect(
      canvas.getByRole("heading", { name: "Add an agent" }),
    ).toBeVisible();
  },
};

export const RightToLeft: Story = {
  tags: ["rtl"],
  args: {
    ...All.args,
    subjects: {
      result: rightToLeft.titles.withQuote,
      member: rightToLeft.titles.short,
      "goal-health": rightToLeft.titles.long,
      "removed-space": rightToLeft.titles.long,
      "passed-space": rightToLeft.titles.withQuote,
    },
    request: {
      question: rightToLeft.request.question,
      why: rightToLeft.request.why,
      meanwhile: rightToLeft.request.meanwhile,
    },
  },
};

export const RightToLeftPhone: Story = {
  ...RightToLeft,
  tags: ["rtl"],
  args: { ...RightToLeft.args, phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
