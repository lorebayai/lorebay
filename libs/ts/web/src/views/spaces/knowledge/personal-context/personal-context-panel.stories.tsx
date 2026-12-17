import type { Meta, StoryContext, StoryObj } from "@storybook/react-vite";
import { expect, userEvent, waitFor, within } from "storybook/test";
import { KnowledgeStory } from "../../../../sample/knowledge-story";

const meta = {
  title: "Spaces/Knowledge/Personal context",
  component: KnowledgeStory,
  parameters: { layout: "fullscreen" },
  args: { state: "quiet" },
} satisfies Meta<typeof KnowledgeStory>;
export default meta;

type Story = StoryObj<typeof meta>;
type Panel = StoryContext["canvas"];
type Steps = (panel: Panel, page: Panel) => Promise<void>;

function story(personalContext: string, steps?: Steps, state = "quiet"): Story {
  return {
    args: { state, personalContext },
    play: async ({ args, canvasElement }) => {
      const page = within(canvasElement.ownerDocument.body);
      if (args.phone) {
        await userEvent.click(
          await page.findByRole("button", { name: "More for Knowledge" }),
        );
        await userEvent.click(
          await page.findByRole("menuitem", { name: "Personal context" }),
        );
      } else {
        await userEvent.click(
          await page.findByRole("button", { name: "Personal context" }),
        );
      }
      const panel = within(
        await page.findByRole("dialog", { name: "Personal context" }),
      );
      await steps?.(panel, page);
    },
  };
}

function onPhone(desktop: Story): Story {
  return {
    ...desktop,
    args: { ...desktop.args, phone: true },
    globals: { viewport: { value: "phone", isRotated: false } },
  };
}

async function press(scope: Panel, name: string) {
  await userEvent.click(await scope.findByRole("button", { name }));
}

async function write(panel: Panel, text: string) {
  await press(panel, "Edit");
  const field = await panel.findByRole("textbox");
  await userEvent.clear(field);
  await userEvent.click(field);
  await userEvent.paste(text);
}

const revised = [
  "Keep replies to two bullets, then the numbers.",
  "Quote prices in euros, without cents.",
  "Call the field app “Crew”, never “the scheduler”.",
].join("\n");

export const Empty: Story = {
  ...story("empty", async (panel) => {
    await panel.findByText("No Personal context in this space.");
  }),
  name: "No saved text",
};
export const EmptyPhone: Story = {
  ...onPhone(Empty),
  name: "No saved text on a phone",
};

export const Saved: Story = {
  ...story("saved", async (panel) => {
    await panel.findByText(/Keep replies to three bullets/u);
  }),
  name: "Saved text",
};
export const SavedPhone: Story = {
  ...onPhone(Saved),
  name: "Saved text on a phone",
};

export const Approved: Story = {
  ...story("approved", async (panel) => {
    await panel.findByText(/approved by Elena Ortiz/u);
  }),
  name: "Saved from an approved suggestion",
};
export const ApprovedPhone: Story = {
  ...onPhone(Approved),
  name: "Saved from an approved suggestion on a phone",
};

export const Editing: Story = {
  ...story("saved", (panel) => write(panel, revised)),
  name: "Editing",
};
export const EditingPhone: Story = {
  ...onPhone(Editing),
  name: "Editing on a phone",
};

export const TooLong: Story = {
  ...story("worst", async (panel) => {
    await press(panel, "Edit");
    const field = await panel.findByRole("textbox");
    await userEvent.type(field, "!");
    await panel.findByText(
      "Personal context is 2,001 characters. The limit is 2,000.",
    );
    await press(panel, "Cut 1 character");
    await expect(field).toHaveFocus();
  }),
  name: "Text over the limit",
};
export const TooLongPhone: Story = {
  ...onPhone(TooLong),
  name: "Text over the limit on a phone",
};

export const SecretRemoved: Story = {
  ...story("saved", async (panel) => {
    await write(panel, `${revised}\nStaging password: harvest-42-lantern`);
    await press(panel, "Save");
    await panel.findByText(
      "1 secret removed from Personal context on line 4. Rotate it.",
    );
  }),
  name: "Saved with a secret removed",
};
export const SecretRemovedPhone: Story = {
  ...onPhone(SecretRemoved),
  name: "Saved with a secret removed on a phone",
};

export const ChangedWhileEditing: Story = {
  ...story("changed", async (panel) => {
    await write(panel, revised);
    await press(panel, "Save");
    await panel.findByText("Latest saved text");
    await expect(panel.getByLabelText("Your unsent edits")).toHaveValue(
      revised,
    );
  }),
  name: "Changed while editing",
};
export const ChangedWhileEditingPhone: Story = {
  ...onPhone(ChangedWhileEditing),
  name: "Changed while editing on a phone",
};

export const Deleting: Story = {
  ...story("saved", async (panel, page) => {
    await press(panel, "Delete");
    await page.findByRole("alertdialog");
  }),
  name: "Deleting",
};
export const DeletingPhone: Story = {
  ...onPhone(Deleting),
  name: "Deleting on a phone",
};

export const CouldNotLoad: Story = {
  ...story("unreachable", async (panel) => {
    await panel.findByRole("button", { name: "Try again" });
  }),
  name: "Couldn’t load",
};
export const CouldNotLoadPhone: Story = {
  ...onPhone(CouldNotLoad),
  name: "Couldn’t load on a phone",
};

export const Loading: Story = {
  ...story("loading"),
  name: "Loading",
};
export const LoadingPhone: Story = {
  ...onPhone(Loading),
  name: "Loading on a phone",
};

const viewerLine =
  "Viewer in Crew launch · set by Crew launch. You can only read Personal context.";

export const Viewer: Story = {
  ...story(
    "viewer",
    async (panel) => {
      await panel.findByText(viewerLine);
    },
    "viewer",
  ),
  name: "Viewer",
};
export const ViewerPhone: Story = {
  ...onPhone(Viewer),
  name: "Viewer on a phone",
};

export const ViewerEmpty: Story = {
  ...story(
    "viewer-empty",
    async (panel) => {
      await panel.findByText(viewerLine);
    },
    "viewer",
  ),
  name: "Viewer with no saved text",
};
export const ViewerEmptyPhone: Story = {
  ...onPhone(ViewerEmpty),
  name: "Viewer with no saved text on a phone",
};

export const ReadOnlySpace: Story = {
  ...story(
    "archived",
    async (panel) => {
      await panel.findByRole("button", { name: "Delete" });
    },
    "readonly",
  ),
  name: "Read-only space",
};
export const ReadOnlySpacePhone: Story = {
  ...onPhone(ReadOnlySpace),
  name: "Read-only space on a phone",
};

export const ReadOnlySpaceViewer: Story = {
  ...story(
    "viewer",
    async (panel) => {
      await panel.findByText(viewerLine);
    },
    "readonly",
  ),
  name: "Viewer in a read-only space",
};
export const ReadOnlySpaceViewerPhone: Story = {
  ...onPhone(ReadOnlySpaceViewer),
  name: "Viewer in a read-only space on a phone",
};

export const WorstCase: Story = {
  ...story("worst", async (panel) => {
    await panel.findByText(/Aleksandra Wiśniewska-Kowalczyk/u);
  }),
  name: "Worst case",
};
export const WorstCasePhone: Story = {
  ...onPhone(WorstCase),
  name: "Worst case on a phone",
};

export const ClearsOnClose: Story = {
  ...story("saved", async (panel, page) => {
    await write(panel, revised);
    await press(panel, "Close Personal context");
    await waitFor(() => expect(page.queryByRole("dialog")).toBeNull());
    await press(page, "Personal context");
    const reopened = within(
      await page.findByRole("dialog", { name: "Personal context" }),
    );
    await reopened.findByText(/Keep replies to three bullets/u);
  }),
  name: "Closing drops unsent edits",
};
