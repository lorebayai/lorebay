import type { Meta, StoryContext, StoryObj } from "@storybook/react-vite";
import { expect, userEvent, waitFor, within } from "storybook/test";
import { KnowledgeStory } from "../../../../sample/knowledge-story";
import { readToEnd } from "../../../../sample/story-read-first";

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
    await panel.findByText(
      (_, element) =>
        element?.tagName === "SPAN" &&
        /approved by Elena Ortiz/u.test(element.textContent),
    );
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

async function pickLines(panel: Panel, first: number, last: number) {
  const list = await panel.findByRole("listbox", { name: "Lines to share" });
  const options = await within(list).findAllByRole("option");
  const start = options.at(first - 1);
  const end = options.at(last - 1);
  if (!start || !end) {
    throw new Error(`Expected lines ${String(first)}..${String(last)}`);
  }
  await userEvent.click(start);
  if (last !== first) await userEvent.click(end);
}

async function fillShare(
  panel: Panel,
  {
    first = 1,
    last = 2,
    path,
    summary,
  }: { first?: number; last?: number; path: string; summary: string },
) {
  await press(panel, "Propose to Knowledge");
  await pickLines(panel, first, last);
  await userEvent.type(
    await panel.findByLabelText("Folder and page name"),
    path,
  );
  await userEvent.type(await panel.findByLabelText("Summary"), summary);
}

export const Suggestion: Story = {
  ...story("suggestion", async (panel) => {
    await expect(await panel.findByText("Current text")).toBeVisible();
    await panel.findByText("Proposed text");
    await panel.findByText(/If you approve:/u);
    await readToEnd(panel);
    await panel.findByRole("button", { name: "Approve" });
  }),
  name: "Suggestion waiting",
};
export const SuggestionPhone: Story = {
  ...onPhone(Suggestion),
  name: "Suggestion waiting on a phone",
};

export const FirstSuggestion: Story = {
  ...story("suggestion-empty", async (panel) => {
    await expect(await panel.findByText("Current text")).toBeVisible();
    await panel.findByText("No Personal context in this space.");
    await panel.findByText("Proposed text");
    await panel.findByText(/If you approve:/u);
  }),
  name: "Suggestion with no saved text",
};
export const FirstSuggestionPhone: Story = {
  ...onPhone(FirstSuggestion),
  name: "Suggestion with no saved text on a phone",
};

export const ReadOnlySpaceSuggestion: Story = {
  ...story(
    "archived-suggestion",
    async (panel) => {
      await panel.findByText("Proposed text");
      await panel.findByRole("button", { name: "Decline" });
      await expect(panel.queryByRole("button", { name: "Approve" })).toBeNull();
    },
    "readonly",
  ),
  name: "Suggestion in a read-only space",
};
export const ReadOnlySpaceSuggestionPhone: Story = {
  ...onPhone(ReadOnlySpaceSuggestion),
  name: "Suggestion in a read-only space on a phone",
};

export const ReadOnlySpaceFirstSuggestion: Story = {
  ...story(
    "archived-suggestion-empty",
    async (panel) => {
      await panel.findByText("No Personal context in this space.");
      await panel.findByRole("button", { name: "Decline" });
      await expect(panel.queryByRole("button", { name: "Approve" })).toBeNull();
    },
    "readonly",
  ),
  name: "Suggestion with no saved text in a read-only space",
};
export const ReadOnlySpaceFirstSuggestionPhone: Story = {
  ...onPhone(ReadOnlySpaceFirstSuggestion),
  name: "Suggestion with no saved text in a read-only space on a phone",
};

export const ChoosingLines: Story = {
  ...story("saved", async (panel) => {
    await press(panel, "Propose to Knowledge");
    await expect(
      await panel.findByRole("button", { name: "Preview" }),
    ).toBeDisabled();
    await pickLines(panel, 1, 3);
    await expect(
      await panel.findByRole("button", { name: "Preview" }),
    ).toBeEnabled();
    await userEvent.type(
      await panel.findByLabelText("Folder and page name"),
      "pricing/partner-rules",
    );
    await userEvent.type(
      await panel.findByLabelText("Summary"),
      "Pricing rules and product naming for partners.",
    );
    await panel.findByText("Lines 1 to 3 selected.");
  }),
  name: "Choosing lines",
};
export const ChoosingLinesPhone: Story = {
  ...onPhone(ChoosingLines),
  name: "Choosing lines on a phone",
};
export const ChoosingLastLines: Story = {
  ...story("saved", async (panel) => {
    await press(panel, "Propose to Knowledge");
    await pickLines(panel, 5, 6);
    await panel.findByText("Lines 5 to 6 selected.");
  }),
  name: "Choosing the last lines",
};
export const ChoosingLastLinesPhone: Story = {
  ...onPhone(ChoosingLastLines),
  name: "Choosing the last lines on a phone",
};

export const PathTaken: Story = {
  ...story("saved", async (panel) => {
    await fillShare(panel, {
      path: "sales/discounts",
      summary: "Quote partner prices in whole euros.",
    });
    await press(panel, "Preview");
    await panel.findByText(
      "An entry already holds sales/discounts. Choose another folder and page name.",
    );
  }),
  name: "Path already taken",
};
export const PathTakenPhone: Story = {
  ...onPhone(PathTaken),
  name: "Path already taken on a phone",
};

export const BeforeSending: Story = {
  ...story("saved", async (panel) => {
    await fillShare(panel, {
      first: 2,
      last: 3,
      path: "pricing/prices-and-names",
      summary: "How we write prices and name the field app.",
    });
    await press(panel, "Preview");
    await panel.findByText("Review before sending");
    await panel.findByRole("button", { name: "Send for review" });
  }),
  name: "Review before sending",
};
export const BeforeSendingPhone: Story = {
  ...onPhone(BeforeSending),
  name: "Review before sending on a phone",
};

export const SummarySecretRemoved: Story = {
  ...story("saved", async (panel) => {
    await fillShare(panel, {
      first: 5,
      last: 5,
      path: "pricing/partner-review",
      summary: "Partner rule password: harvest-42-lantern",
    });
    await press(panel, "Preview");
    await panel.findByText("1 secret removed from the summary. Rotate it.");
  }),
  name: "Review with a secret removed from the summary",
};
export const SummarySecretRemovedPhone: Story = {
  ...onPhone(SummarySecretRemoved),
  name: "Review with a secret removed from the summary on a phone",
};

export const AfterSending: Story = {
  ...story("saved", async (panel) => {
    await fillShare(panel, {
      first: 2,
      last: 3,
      path: "pricing/prices-and-names",
      summary: "How we write prices and name the field app.",
    });
    await press(panel, "Preview");
    await press(panel, "Send for review");
    await panel.findByText("Sent for review");
    await panel.findByText("What stays");
  }),
  name: "After sending",
};
export const AfterSendingPhone: Story = {
  ...onPhone(AfterSending),
  name: "After sending on a phone",
};

export const RemovingEverything: Story = {
  ...story("saved", async (panel) => {
    await fillShare(panel, {
      first: 1,
      last: 6,
      path: "pricing/crew-rules",
      summary: "Move all Crew guidance into Knowledge.",
    });
    await press(panel, "Preview");
    await press(panel, "Send for review");
    await panel.findByRole("button", { name: "Delete" });
  }),
  name: "Removing every line",
};
export const RemovingEverythingPhone: Story = {
  ...onPhone(RemovingEverything),
  name: "Removing every line on a phone",
};

export const ChangedWhileChoosing: Story = {
  ...story("changed", async (panel) => {
    await fillShare(panel, {
      path: "pricing/prices-and-names",
      summary: "How we write prices and name the field app.",
    });
    await press(panel, "Preview");
    await panel.findByText(
      "Your Personal context changed. Read it again before continuing.",
    );
    await panel.findByRole("button", { name: "Read it again" });
    await panel.findByText("Choose the first line.");
    const preview = await panel.findByRole("button", { name: "Preview" });
    await expect(preview).toBeDisabled();
    await expect(preview).not.toHaveFocus();
  }),
  name: "Changed while choosing lines",
};
export const ChangedWhileChoosingPhone: Story = {
  ...onPhone(ChangedWhileChoosing),
  name: "Changed while choosing lines on a phone",
};

export const WorstCaseSuggestion: Story = {
  ...story("worst-suggestion", async (panel) => {
    await panel.findByText("Proposed text");
    await panel.findByText(/unbedingt vorab/u);
  }),
  name: "Worst case suggestion",
};
export const WorstCaseSuggestionPhone: Story = {
  ...onPhone(WorstCaseSuggestion),
  name: "Worst case suggestion on a phone",
};

export const WorstCaseSending: Story = {
  ...story("worst", async (panel) => {
    await press(panel, "Propose to Knowledge");
    await pickLines(panel, 1, 3);
    const pathField = await panel.findByLabelText("Folder and page name");
    await userEvent.click(pathField);
    await userEvent.paste(
      "operations/onboarding/global-revenue-operations/partner-settlement-and-rebate-schedules/quarterly-reconciliation-exception-handling-procedures",
    );
    const summaryField = await panel.findByLabelText("Summary");
    await userEvent.click(summaryField);
    await userEvent.paste(
      "Schadensersatzansprüche-Rückerstattungsbedingungen-Ausnahmeregelung: https://rowanfield.example/handbook/partner-refunds/outside-the-eu/before-the-holiday-cutoff/approval-thresholds",
    );
    await press(panel, "Preview");
    await panel.findByText("Review before sending");
  }),
  name: "Worst case review before sending",
};
export const WorstCaseSendingPhone: Story = {
  ...onPhone(WorstCaseSending),
  name: "Worst case review before sending on a phone",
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

export const SendUnanswered: Story = {
  ...story("unanswered", async (panel) => {
    await fillShare(panel, {
      path: "sales/partner-discounts",
      summary: "Require manager approval before offering partner discounts.",
    });
    await press(panel, "Preview");
    await press(panel, "Send for review");
    await panel.findByText(/No answer came back\. It may have gone through/u);
    await panel.findByRole("button", { name: "Reload" });
    await expect(
      await panel.findByRole("button", { name: "Send for review" }),
    ).toHaveAttribute("aria-disabled", "true");
    await press(panel, "Cancel");
    await press(panel, "Preview");
    await panel.findByText(/No answer came back\. It may have gone through/u);
    await panel.findByRole("button", { name: "Reload" });
    await expect(
      await panel.findByRole("button", { name: "Send for review" }),
    ).toHaveAttribute("aria-disabled", "true");
  }),
  name: "Send with no answer",
};
export const SendUnansweredPhone: Story = {
  ...onPhone(SendUnanswered),
  name: "Send with no answer on a phone",
};

export const ReloadAfterUnansweredSend: Story = {
  ...story("unanswered", async (panel) => {
    await fillShare(panel, {
      path: "sales/partner-discounts",
      summary: "Require manager approval before offering partner discounts.",
    });
    await press(panel, "Preview");
    await press(panel, "Send for review");
    await press(panel, "Cancel");
    await press(panel, "Preview");
    await press(panel, "Reload");
    await panel.findByText(/Keep replies to three bullets/u);
    await fillShare(panel, {
      path: "sales/partner-discounts",
      summary: "Require manager approval before offering partner discounts.",
    });
    await press(panel, "Preview");
    await expect(
      await panel.findByRole("button", { name: "Send for review" }),
    ).toBeEnabled();
  }),
  name: "Reloading after an unanswered send clears the lock",
};

export const SendDropped: Story = {
  ...story("dropped", async (panel) => {
    await fillShare(panel, {
      path: "sales/partner-discounts",
      summary: "Require manager approval before offering partner discounts.",
    });
    await press(panel, "Preview");
    await press(panel, "Send for review");
    await panel.findByText(
      "You appear to be offline. Reconnect and try again.",
    );
    await panel.findByRole("button", { name: "Try again" });
  }),
  name: "Send with the connection dropped",
};

export const ReadItAgainKeepsShareDraft: Story = {
  ...story("changed", async (panel) => {
    await fillShare(panel, {
      path: "sales/prices-and-names",
      summary: "How we write prices and name the field app.",
    });
    await press(panel, "Preview");
    await press(panel, "Read it again");
    await waitFor(() =>
      expect(panel.queryByText(/Your Personal context changed\./u)).toBeNull(),
    );
    await expect(
      await panel.findByLabelText("Folder and page name"),
    ).toHaveValue("sales/prices-and-names");
    await expect(await panel.findByLabelText("Summary")).toHaveValue(
      "How we write prices and name the field app.",
    );
  }),
  name: "Reading again keeps the share draft",
};

export const PathTakenEditStaysInline: Story = {
  ...story("saved", async (panel) => {
    await fillShare(panel, {
      path: "sales/discounts",
      summary: "Quote partner prices in whole euros.",
    });
    await press(panel, "Preview");
    await panel.findByText(
      "An entry already holds sales/discounts. Choose another folder and page name.",
    );
    await userEvent.type(
      await panel.findByLabelText("Folder and page name"),
      "-v2",
    );
    await expect(
      panel.queryByText(/An entry already holds sales\/discounts/u),
    ).toBeNull();
  }),
  name: "Editing a taken path keeps the form banner clear",
};
