import { approvalQuote } from "../../../../sample/proposal-decisions";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, userEvent, waitFor, within } from "storybook/test";
import { KnowledgeStory } from "../../../../sample/knowledge-story";
import { reviseInStory } from "../../../../sample/story-revision";

const meta = {
  title: "Spaces/Knowledge/Review/Proposal queue",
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

async function decide(canvasElement: HTMLElement, decline: boolean) {
  const page = inPage(canvasElement);
  const close = page.queryByRole("button", { name: "Close comments" });
  if (close) {
    await userEvent.click(close);
    await waitFor(() => {
      if (canvasElement.ownerDocument.querySelector("[data-comments-panel]"))
        throw new Error("Comments did not close");
    });
  }
  if (decline) {
    await userEvent.click(await page.findByRole("button", { name: "Decline" }));
    const dialog = within(
      await page.findByRole("dialog", { name: "Decline this change?" }),
    );
    await userEvent.click(
      await dialog.findByRole("button", { name: "Not needed" }),
    );
    await userEvent.click(dialog.getByRole("button", { name: "Decline" }));
  } else {
    await userEvent.click(await page.findByRole("button", { name: "Approve" }));
  }
  await page.findByText(decline ? "Declined by" : "Approved by");
}

const steps = {
  open: [openComments],
  approved: [openComments, (canvasElement) => decide(canvasElement, false)],
  declined: [openComments, (canvasElement) => decide(canvasElement, true)],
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

export const ReviewView: Story = { ...story("review"), name: "Review View" };
export const WithdrawnBatchWithDecline: Story = {
  ...story("review-withdrawn"),
  name: "Withdrawn batch with a recorded decline",
  async play({ canvasElement }) {
    const page = inPage(canvasElement);
    for (const position of ["2 of 3", "3 of 3"]) {
      await userEvent.click(
        await page.findByRole("button", { name: "Next change" }),
      );
      await page.findByText(position);
    }
    await expect(await page.findByText("Declined by")).toBeVisible();
    await expect(page.getByText("Not needed")).toBeVisible();
    await expect(page.getByText("Withdrawn")).toBeVisible();
  },
};
export const ReviewViewPhone: Story = {
  ...story("review", true),
  name: "Review view on a phone",
};
export const ReviewMine: Story = {
  ...story("review-mine"),
  name: "Review · your own change",
};
export const ReviewMinePhone: Story = {
  ...story("review-mine", true),
  name: "Review · your own change on a phone",
};
export const ReviewMineStale: Story = {
  ...story("review-mine-stale"),
  name: "Review · your own change needs redoing",
};
export const ReviewMineStalePhone: Story = {
  ...story("review-mine-stale", true),
  name: "Review · your own change needs redoing on a phone",
};
export const ReviewAgentStale: Story = {
  ...story("review-agent-stale"),
  name: "Review · your agent’s change needs redoing",
};
export const ReviewAgentStalePhone: Story = {
  ...story("review-agent-stale", true),
  name: "Review · your agent’s change needs redoing on a phone",
};
export const ReviewReversalStale: Story = {
  ...story("review-reversal-stale"),
  name: "Review · a reversal that no longer fits",
};
export const ReviewReversalStalePhone: Story = {
  ...story("review-reversal-stale", true),
  name: "Review · a reversal that no longer fits on a phone",
};
export const ReviewOthersRule: Story = {
  ...story("review-others-rule"),
  name: "Review · another’s Rule change",
};
export const ReviewOthersRulePhone: Story = {
  ...story("review-others-rule", true),
  name: "Review · another’s Rule change on a phone",
};
export const ReviewOneTasksBatch: Story = {
  ...story("focused"),
  name: "Review, one task's batch",
};
export const ReviewOneTasksBatchPhone: Story = {
  ...story("focused", true),
  name: "Phone, one proposal",
};
export const ReviewUnread: Story = {
  ...story("review-unread"),
  name: "R-34 · 0 of 3 viewed",
};
export const ReviewUnreadPhone: Story = {
  ...story("review-unread", true),
  name: "R-34 · 0 of 3 viewed on a phone",
};
export const ReviewReady: Story = {
  ...story("review-ready"),
  name: "R-34 · 3 of 3 viewed",
};
export const ReviewReadyPhone: Story = {
  ...story("review-ready", true),
  name: "R-34 · 3 of 3 viewed on a phone",
};
export const ReviewPreview: Story = {
  ...story("review-preview"),
  name: "R-34 · preview as approved",
};
export const ReviewPreviewPhone: Story = {
  ...story("review-preview", true),
  name: "R-34 · preview as approved on a phone",
};
export const ReviewEdit: Story = {
  ...story("review-edit"),
  name: "R-34 · edit",
};
export const ReviewEditPhone: Story = {
  ...story("review-edit", true),
  name: "R-34 · edit on a phone",
};
export const ReviewDecline: Story = {
  ...story("review-decline"),
  name: "R-34 · decline",
};
export const ReviewDeclinePhone: Story = {
  ...story("review-decline", true),
  name: "R-34 · decline on a phone",
};
export const ReviewRule: Story = {
  ...story("review-rule"),
  name: "R-15 · Rule change",
};
export const ReviewRulePhone: Story = {
  ...story("review-rule", true),
  name: "R-15 · Rule change on a phone",
};
export const RuleApproval: Story = {
  ...story("rule-approval"),
  name: "Rule change · confirmation",
};
export const RuleApprovalPhone: Story = {
  ...story("rule-approval", true),
  name: "Rule confirmation on a phone",
};
export const ReviewMove: Story = {
  ...story("review-move"),
  name: "Review · move",
};
export const ReviewMovePhone: Story = {
  ...story("review-move", true),
  name: "Review · move on a phone",
};
export const ReviewRename: Story = {
  ...story("review-rename"),
  name: "Review · rename",
};
export const ReviewRenamePhone: Story = {
  ...story("review-rename", true),
  name: "Review · rename on a phone",
};
export const ReviewLinks: Story = {
  ...story("review-links"),
  name: "Review · linked entries in a batch",
};
export const ReviewLinksPhone: Story = {
  ...story("review-links", true),
  name: "Review · linked entries in a batch on a phone",
};
export const ReviewNew: Story = {
  ...story("review-new"),
  name: "Review · new entry",
};
export const ReviewNewPhone: Story = {
  ...story("review-new", true),
  name: "Review · new entry on a phone",
};
export const ReviewRemove: Story = {
  ...story("review-remove"),
  name: "Review · removal",
};
export const ReviewRemovePhone: Story = {
  ...story("review-remove", true),
  name: "Review · removal on a phone",
};
export const ReviewStale: Story = {
  ...story("review-stale"),
  name: "Review · out of date",
};
export const ReviewStalePhone: Story = {
  ...story("review-stale", true),
  name: "Review · out of date on a phone",
};
export const ReviewRevised: Story = {
  ...story("review-revised"),
  name: "Review · changed since opened",
  async play({ canvasElement }) {
    const page = inPage(canvasElement);
    const showRest = await page.findAllByRole("button", {
      name: "Show the rest",
    });
    await expect(showRest.length).toBeGreaterThan(0);
    for (const button of showRest) await expect(button).toBeEnabled();
    const whole = await page.findByRole("button", { name: "The whole entry" });
    whole.scrollIntoView({ block: "center" });
    const approve = await page.findByRole("button", { name: "Approve" });
    await waitFor(() => expect(approve).toBeEnabled());
  },
};
export const ReviewRevisedWhileOpen: Story = {
  ...story("review-ready"),
  name: "Review · revised while open",
  async play({ canvasElement }) {
    const page = inPage(canvasElement);
    await page.findByRole("button", { name: /^Approve/ });
    reviseInStory();
    const show = await page.findByRole("button", {
      name: "Show the new version",
    });
    await expect(page.queryByText(/the week after/)).toBeNull();
    await expect(page.getByRole("button", { name: /^Approve/ })).toBeDisabled();
    await userEvent.click(show);
    await expect(
      (await page.findAllByText(/the week after/))[0],
    ).toBeInTheDocument();
  },
};
export const ReviewRevisedPhone: Story = {
  ...story("review-revised", true),
  name: "Review · changed since opened on a phone",
};
export const ReviewOwn: Story = {
  ...story("review-own"),
  name: "Review · own party",
};
export const ReviewOwnPhone: Story = {
  ...story("review-own", true),
  name: "Review · own party on a phone",
};
export const ReviewContributor: Story = {
  ...story("review-contributor"),
  name: "Review · Contributor",
};
export const ReviewContributorPhone: Story = {
  ...story("review-contributor", true),
  name: "Review · Contributor on a phone",
};
export const ReviewDecided: Story = {
  ...story("review-decided"),
  name: "Review · decided elsewhere",
};
export const ReviewDecidedPhone: Story = {
  ...story("review-decided", true),
  name: "Review · decided elsewhere on a phone",
};
export const ReviewDecidedSingle: Story = {
  ...story("review-decided-single"),
  name: "Review · decided with one change waiting",
};
export const ReviewDecidedSinglePhone: Story = {
  ...story("review-decided-single", true),
  name: "Review · decided with one change waiting on a phone",
};
export const ReviewMixed: Story = {
  ...story("review-mixed"),
  name: "Review · partly stale, one declined",
};
export const ReviewMixedPhone: Story = {
  ...story("review-mixed", true),
  name: "Review · partly stale, one declined on a phone",
};
export const ReviewTakenBack: Story = {
  ...story("review-taken-back"),
  name: "Review · one approval taken back",
  async play({ canvasElement }) {
    const page = inPage(canvasElement);
    await expect(page.getByText(/Taken back by/)).toBeVisible();
    await expect(page.getByText(/2 approved.*1 taken back/)).toBeVisible();
  },
};
export const ReviewTakenBackPhone: Story = {
  ...story("review-taken-back", true),
  name: "Review · one approval taken back on a phone",
  async play({ canvasElement }) {
    await expect(
      inPage(canvasElement).getByText(/Taken back by/),
    ).toBeVisible();
  },
};
export const ReviewEmpty: Story = {
  ...story("review-empty"),
  name: "Review · nothing waiting",
};
export const ReviewEmptyPhone: Story = {
  ...story("review-empty", true),
  name: "Review · nothing waiting on a phone",
};
export const EndOfBatch: Story = {
  ...story("review-end"),
  name: "R-34 · end of batch",
};
export const EndOfBatchPhone: Story = {
  ...story("review-end", true),
  name: "Phone, the end of a batch",
};
export const CanAlsoDecide: Story = {
  ...story("can-also-decide"),
  name: "Review · can also decide",
};
export const CanAlsoDecidePhone: Story = {
  ...story("can-also-decide", true),
  name: "Review · can also decide on a phone",
};
export const ProposalCommentsApproved: Story = {
  ...commentStory(
    "Decided proposal",
    "proposal-comments",
    false,
    steps.approved,
  ),
  name: "Decided proposal",
};
export const ProposalCommentsApprovedPhone: Story = {
  ...commentStory(
    "Decided proposal on a phone",
    "proposal-comments",
    true,
    steps.approved,
  ),
  name: "Decided proposal on a phone",
};
export const ProposalCommentsDeclined: Story = {
  ...commentStory(
    "Declined with Comments open",
    "proposal-comments",
    false,
    steps.declined,
  ),
  name: "Declined with Comments open",
};
export const ProposalCommentsDeclinedPhone: Story = {
  ...commentStory(
    "Declined with Comments open on a phone",
    "proposal-comments",
    true,
    steps.declined,
  ),
  name: "Declined with Comments open on a phone",
};
export const ProposalCommentsDecidedViewer: Story = {
  ...commentStory(
    "Approved, Viewer",
    "proposal-comments-decided-viewer",
    false,
    steps.open,
  ),
  name: "Approved, Viewer",
};
export const ProposalCommentsDecidedViewerPhone: Story = {
  ...commentStory(
    "Approved, Viewer on a phone",
    "proposal-comments-decided-viewer",
    true,
    steps.open,
  ),
  name: "Approved, Viewer on a phone",
};
export const ProposalErased: Story = {
  ...commentStory("Erased proposal", "proposal-erased", false),
  name: "Erased proposal",
};
export const ProposalErasedPhone: Story = {
  ...commentStory("Erased proposal on a phone", "proposal-erased", true),
  name: "Erased proposal on a phone",
};
export const EndOfBatchPhoneSummary: Story = {
  ...story("review-end", true),
  name: "End Of Batch Phone",
};

export const RequestErased: Story = {
  ...story("request-erased"),
  name: "Erased request",
};
export const RequestErasedPhone: Story = {
  ...story("request-erased", true),
  name: "Erased request on a phone",
};

export const RelayBatch: Story = {
  ...story("review-relayed-batch"),
  tags: ["rtl"],
  name: "A batch with decisions made in chat",
};

export const RelayBatchPhone: Story = {
  ...story("review-relayed-batch", true),
  tags: ["rtl"],
  name: "A batch with decisions made in chat on a phone",
};

export const RelayBatchReader: Story = {
  ...story("review-relayed-reader"),
  tags: ["rtl"],
  name: "A batch read by someone else",
  async play({ canvasElement }) {
    const page = inPage(canvasElement);
    await expect(
      await page.findByText(approvalQuote, { exact: false }),
    ).toBeVisible();
    await expect(
      page.queryByRole("button", { name: /^Not me$/u }),
    ).not.toBeInTheDocument();
  },
};

export const RelayBatchReaderPhone: Story = {
  ...RelayBatchReader,
  ...story("review-relayed-reader", true),
  tags: ["rtl"],
  name: "A batch read by someone else on a phone",
};
