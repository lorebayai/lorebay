import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, userEvent, waitFor, within } from "storybook/test";
import { commentExamples } from "../../../../sample/comments";
import { KnowledgeStory } from "../../../../sample/knowledge-story";

const meta = {
  title: "Shell/Comments/Proposal threads",
  component: KnowledgeStory,
  parameters: { layout: "fullscreen" },
  args: { state: "review" },
} satisfies Meta<typeof KnowledgeStory>;

export default meta;
type Story = StoryObj<typeof meta>;

function story(state: string, phone = false): Story {
  return {
    args: { state, phone },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}

type Step = (canvasElement: HTMLElement) => Promise<unknown>;

const draft = commentExamples.proposal.draft;

function inPage(canvasElement: HTMLElement) {
  return within(canvasElement.ownerDocument.body);
}

async function openComments(canvasElement: HTMLElement) {
  await canvasElement.ownerDocument.fonts.ready;
  const page = inPage(canvasElement);
  await userEvent.click(
    await page.findByRole("button", { name: /^More for this change/u }),
  );
  await userEvent.click(
    await page.findByRole("menuitem", { name: /^Comments/u }),
  );
  await waitFor(() => {
    if (!canvasElement.ownerDocument.querySelector("[data-comments-panel]"))
      throw new Error("Comments did not open");
  });
}

async function typeDraft(canvasElement: HTMLElement) {
  const field = await inPage(canvasElement).findByRole("textbox", {
    name: "Write a comment",
  });
  await userEvent.clear(field);
  await userEvent.click(field);
  await userEvent.paste(draft);
}

async function closeComments(canvasElement: HTMLElement) {
  const page = inPage(canvasElement);
  const close = page.queryByRole("button", { name: "Close comments" });
  if (close) await userEvent.click(close);
  else await userEvent.keyboard("{Escape}");
  await waitFor(() =>
    expect(
      canvasElement.ownerDocument.querySelector("[data-comments-panel]"),
    ).toBeNull(),
  );
}

async function openOwnerMenu(canvasElement: HTMLElement) {
  const page = inPage(canvasElement);
  const [first] = await page.findAllByRole("button", {
    name: /More for \u2068Maya Chen\u2069’s comment/u,
  });
  if (!first) throw new Error("Owner actions unavailable");
  await userEvent.click(first);
  return page.findByText("Remove text…");
}

async function confirmRemoval(canvasElement: HTMLElement) {
  await userEvent.click(await openOwnerMenu(canvasElement));
  return inPage(canvasElement).findByRole("alertdialog", {
    name: "Remove this comment's text?",
  });
}

const steps = {
  open: [openComments],
  ownerMenu: [openComments, openOwnerMenu],
  ownerConfirm: [openComments, confirmRemoval],
  ownerRemoved: [
    openComments,
    async (canvasElement) => {
      const confirm = await confirmRemoval(canvasElement);
      await userEvent.click(
        within(confirm).getByRole("button", { name: "Remove text" }),
      );
      await inPage(canvasElement).findByText(
        (_, element) =>
          element?.tagName === "P" &&
          element.textContent === "removed by Dana · Nov 25",
      );
    },
  ],
  failed: [
    openComments,
    typeDraft,
    async (canvasElement) => {
      const page = inPage(canvasElement);
      await userEvent.click(
        await page.findByRole("button", { name: "Post comment" }),
      );
      await page.findByText("Couldn't send. Try again.", { selector: "p" });
    },
  ],
  draft: [
    openComments,
    typeDraft,
    async (canvasElement) => {
      const page = inPage(canvasElement);
      await closeComments(canvasElement);
      await openComments(canvasElement);
      const field = await page.findByRole("textbox", {
        name: "Write a comment",
      });
      if (!(field instanceof HTMLTextAreaElement) || field.value !== draft)
        throw new Error("The draft changed after closing comments");
    },
  ],
  batchDraft: [
    openComments,
    typeDraft,
    async (canvasElement) => {
      const [first, second] =
        canvasElement.querySelectorAll<HTMLElement>("[data-queue-row]");
      if (!first || !second) throw new Error("Expected two review rows");
      const page = inPage(canvasElement);
      const field = () =>
        page.findByRole("textbox", { name: "Write a comment" });
      await userEvent.click(first);
      await waitFor(() =>
        expect(
          page.queryByRole("textbox", { name: "Write a comment" }),
        ).toBeNull(),
      );
      await openComments(canvasElement);
      await expect(await field()).toHaveValue("");
      await userEvent.click(second);
      await openComments(canvasElement);
      await expect(await field()).toHaveValue(draft);
      await closeComments(canvasElement);
    },
  ],
  linkedBatch: [
    async (canvasElement) => {
      await inPage(canvasElement).findByText(commentExamples.proposal.question);
      await waitFor(() =>
        expect(
          canvasElement.ownerDocument.querySelector(
            "[data-comments-panel] [data-highlighted]",
          ),
        ).not.toBeNull(),
      );
    },
  ],
} satisfies Record<string, readonly Step[]>;

function commentStory(
  name: string,
  state: string,
  phone: boolean,
  play?: readonly Step[],
): Story {
  return {
    ...story(state, phone),
    name,
    ...(play && {
      async play({ canvasElement }) {
        for (const step of play) await step(canvasElement);
      },
    }),
  };
}

export const ProposalComments: Story = {
  ...commentStory("Closed", "proposal-comments", false),
  name: "Closed",
};
export const ProposalCommentsPhone: Story = {
  ...commentStory("Closed on a phone", "proposal-comments", true),
  name: "Closed on a phone",
};
export const ProposalCommentsOpen: Story = {
  ...commentStory(
    "Comments on a proposal",
    "proposal-comments",
    false,
    steps.open,
  ),
  name: "Comments on a proposal",
};
export const ProposalCommentsOpenPhone: Story = {
  ...commentStory(
    "Comments on a proposal on a phone",
    "proposal-comments",
    true,
    steps.open,
  ),
  name: "Comments on a proposal on a phone",
};
export const ProposalCommentsEmpty: Story = {
  ...commentStory(
    "No comments yet",
    "proposal-comments-empty",
    false,
    steps.open,
  ),
  name: "No comments yet",
};
export const ProposalCommentsEmptyPhone: Story = {
  ...commentStory(
    "No comments yet on a phone",
    "proposal-comments-empty",
    true,
    steps.open,
  ),
  name: "No comments yet on a phone",
};
export const ProposalCommentsLong: Story = {
  ...commentStory("Long thread", "proposal-comments-long", false, steps.open),
  name: "Long thread",
};
export const ProposalCommentsLongPhone: Story = {
  ...commentStory(
    "Long thread on a phone",
    "proposal-comments-long",
    true,
    steps.open,
  ),
  name: "Long thread on a phone",
};
export const ProposalCommentsViewer: Story = {
  ...commentStory("Viewer", "proposal-comments-viewer", false, steps.open),
  name: "Viewer",
};
export const ProposalCommentsViewerPhone: Story = {
  ...commentStory(
    "Viewer on a phone",
    "proposal-comments-viewer",
    true,
    steps.open,
  ),
  name: "Viewer on a phone",
};
export const ProposalCommentsOwnerMenu: Story = {
  ...commentStory(
    "Owner, Remove text",
    "proposal-comments-owner",
    false,
    steps.ownerMenu,
  ),
  name: "Owner, Remove text",
};
export const ProposalCommentsOwnerMenuPhone: Story = {
  ...commentStory(
    "Owner, Remove text on a phone",
    "proposal-comments-owner",
    true,
    steps.ownerMenu,
  ),
  name: "Owner, Remove text on a phone",
};
export const ProposalCommentsOwnerConfirm: Story = {
  ...commentStory(
    "Confirmation",
    "proposal-comments-owner",
    false,
    steps.ownerConfirm,
  ),
  name: "Confirmation",
};
export const ProposalCommentsOwnerConfirmPhone: Story = {
  ...commentStory(
    "Confirmation on a phone",
    "proposal-comments-owner",
    true,
    steps.ownerConfirm,
  ),
  name: "Confirmation on a phone",
};
export const ProposalCommentsOwnerRemoved: Story = {
  ...commentStory(
    "Text removed",
    "proposal-comments-owner",
    false,
    steps.ownerRemoved,
  ),
  name: "Text removed",
};
export const ProposalCommentsOwnerRemovedPhone: Story = {
  ...commentStory(
    "Text removed on a phone",
    "proposal-comments-owner",
    true,
    steps.ownerRemoved,
  ),
  name: "Text removed on a phone",
};
export const ProposalCommentsFailed: Story = {
  ...commentStory(
    "Send failed",
    "proposal-comments-failed",
    false,
    steps.failed,
  ),
  name: "Send failed",
};
export const ProposalCommentsFailedPhone: Story = {
  ...commentStory(
    "Send failed on a phone",
    "proposal-comments-failed",
    true,
    steps.failed,
  ),
  name: "Send failed on a phone",
};
export const ProposalCommentsDraft: Story = {
  ...commentStory("Draft kept", "proposal-comments", false, steps.draft),
  name: "Draft kept",
};
export const ProposalCommentsDraftPhone: Story = {
  ...commentStory(
    "Draft kept on a phone",
    "proposal-comments",
    true,
    steps.draft,
  ),
  name: "Draft kept on a phone",
};
export const ProposalCommentsBatch: Story = {
  ...commentStory(
    "A batch",
    "proposal-comments-batch-linked",
    false,
    steps.linkedBatch,
  ),
  name: "A batch",
};
export const ProposalCommentsBatchPhone: Story = {
  ...commentStory(
    "A batch on a phone",
    "proposal-comments-batch-linked",
    true,
    steps.linkedBatch,
  ),
  name: "A batch on a phone",
};
export const ProposalCommentsBatchClosed = commentStory(
  "A batch, comments closed",
  "proposal-comments-batch",
  false,
  steps.batchDraft,
);
export const ProposalCommentsBatchClosedPhone = commentStory(
  "A batch, comments closed on a phone",
  "proposal-comments-batch",
  true,
);
export const ProposalCommentsRule: Story = {
  ...commentStory("A Rule change", "proposal-comments-rule", false, steps.open),
  name: "A Rule change",
};
export const ProposalCommentsRulePhone: Story = {
  ...commentStory(
    "A Rule change on a phone",
    "proposal-comments-rule",
    true,
    steps.open,
  ),
  name: "A Rule change on a phone",
};
