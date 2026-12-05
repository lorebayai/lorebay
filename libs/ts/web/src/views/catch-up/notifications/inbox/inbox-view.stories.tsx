import { expect, within } from "storybook/test";
import type { Meta, StoryObj } from "@storybook/react-vite";
import type { InboxStoryState } from "../../../../sample/inbox";
import { InboxStory, OwnAgentInboxStory } from "../../../../sample/inbox-story";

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

export const All = { ...scenario("all"), name: "The All tab" };

export const AllPhone = {
  ...scenario("all", true),
  name: "The All tab on a phone",
};

export const AllRead = {
  ...scenario("all-read"),
  name: "All · after Mark all read",
};

export const AllReadPhone = {
  ...scenario("all-read", true),
  name: "All · after Mark all read · phone",
};

export const InYourName = {
  ...scenario("in-your-name"),
  name: "All · In your name",
};

export const InYourNamePhone = {
  ...scenario("in-your-name", true),
  name: "All · In your name · phone",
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
  ...scenario("all-empty"),
  name: "All · Nothing here yet",
};

export const AllEmptyPhone = {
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

export const NamespaceOne = {
  ...scenario("namespace-one"),
  name: "Shell · one organization",
};

export const NamespaceOnePhone = {
  ...scenario("namespace-one", true),
  name: "Shell · one organization · phone",
};

export const NamespaceMany = {
  ...scenario("namespace-many"),
  name: "Shell · several organizations",
};

export const NamespaceManyPhone = {
  ...scenario("namespace-many", true),
  name: "Shell · several organizations · phone",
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
    await expect(
      canvas.getByRole("button", { name: "Mark all read" }),
    ).toBeVisible();
    await userEvent.click(canvas.getByRole("button", { name: "Filters" }));
    const sheet = await within(canvasElement.ownerDocument.body).findByRole(
      "dialog",
      { name: "Filters" },
    );
    await expect(sheet).toBeVisible();
    await expect(
      within(sheet).getByRole("button", { name: "Apply filters" }),
    ).toBeEnabled();
  },
};

export const MarkAllRead: Story = {
  ...scenario("all"),
  name: "Mark all Inbox updates read",
  play: async ({ canvas, userEvent }) => {
    const mark = canvas.getByRole("button", { name: "Mark all read" });
    await userEvent.click(mark);
    await expect(mark).not.toBeInTheDocument();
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
  ...productRequest("Your agent's product request", { kind: "one" }),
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
  ...productRequest("Prepare launch notes on a phone", {
    kind: "create",
    phone: true,
  }),
  name: "Prepare launch notes on a phone",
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
    const approve = canvas.getByRole("button", { name: /approve.*3/i });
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
  ...productRequest("Preparation declined", {
    kind: "create",
    state: "declined",
  }),
  name: "Preparation declined",
};
export const ProductCreationDeclinedPhone: Story = {
  ...productRequest("Preparation declined on a phone", {
    kind: "create",
    state: "declined",
    phone: true,
  }),
  name: "Preparation declined on a phone",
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
  ...productRequest("Preparation request withdrawn", {
    kind: "create",
    state: "withdrawn",
  }),
  name: "Preparation request withdrawn",
};
export const ProductCreationWithdrawnPhone: Story = {
  ...productRequest("Preparation request withdrawn on a phone", {
    kind: "create",
    state: "withdrawn",
    phone: true,
  }),
  name: "Preparation request withdrawn on a phone",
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
  ...productRequest("Launch notes prepared", {
    kind: "create",
    state: "decided",
  }),
  name: "Launch notes prepared",
};
export const ProductCreationDecidedPhone: Story = {
  ...productRequest("Launch notes prepared on a phone", {
    kind: "create",
    state: "decided",
    phone: true,
  }),
  name: "Launch notes prepared on a phone",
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
    await userEvent.click(
      canvas.getByRole("button", { name: /Approve: Create Launch notes/ }),
    );
    await expect(
      await canvas.findByRole("heading", { name: "Launch notes" }),
    ).toBeVisible();
    await expect(
      canvas.getByRole("heading", { name: "Copy the join prompt" }),
    ).toBeVisible();
  },
};
