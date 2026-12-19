import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { FrameWebBase } from "../../../../shell/app-frame";
import { sampleNavigation, sharedFrame } from "../../../../sample/frame";
import {
  focusedKnowledgeBatch,
  focusedQuill,
  focusedResearchSpace,
} from "../../../../sample/focused-request";
import { TaskStory } from "../../../../sample/task-story";
import { sampleBases } from "../../../../sample/ways-in";
import { hasReview } from "../../../../tables/review-decision";
import type { Request } from "../../requests/request";
import { FocusedRequestView } from "../../requests/focused-request/focused-request-view";
import type { KnowledgeReviewActions } from "../../requests/waiting-on-you/review-evidence";

function allOpen(request: Request): Request {
  const review = request.review;
  if (review?.kind !== "knowledge") return request;
  return {
    ...request,
    review: {
      kind: "knowledge",
      proposals: review.proposals.map((proposal) => ({
        ...proposal,
        state: "open",
      })),
    },
  };
}

function withIncomplete(request: Request): Request {
  const review = request.review;
  if (review?.kind !== "knowledge") return request;
  return {
    ...request,
    review: {
      kind: "knowledge",
      proposals: review.proposals.map((proposal) =>
        proposal.id === "plan-limits"
          ? {
              ...proposal,
              complete: false,
              out_of_date: false,
              previousBody: undefined,
            }
          : proposal,
      ),
    },
  };
}

function KnowledgeBatchStory({
  phone = false,
  openAll = false,
  incomplete = false,
}: {
  phone?: boolean;
  openAll?: boolean;
  incomplete?: boolean;
}) {
  const [request, setRequest] = useState<Request>(() => {
    let initial = openAll
      ? allOpen(focusedKnowledgeBatch)
      : focusedKnowledgeBatch;
    if (incomplete) initial = withIncomplete(initial);
    return initial;
  });
  function settle(id: string, state: "approved" | "declined") {
    setRequest((current) => {
      const review = current.review;
      if (review?.kind !== "knowledge") return current;
      return {
        ...current,
        review: {
          kind: "knowledge",
          proposals: review.proposals.map((proposal) =>
            proposal.id === id ? { ...proposal, state } : proposal,
          ),
        },
      };
    });
  }
  const proposals =
    request.review?.kind === "knowledge" ? request.review.proposals : [];
  const offers = (
    id: string,
    operation: "approve_knowledge" | "decline_knowledge",
  ) => {
    const proposal = proposals.find((entry) => entry.id === id);
    return (
      proposal !== undefined &&
      hasReview(
        {
          operation,
          bound: { proposal: id, hash: proposal.change.hash },
        },
        request.review,
      )
    );
  };
  const knowledgeReview: KnowledgeReviewActions = {
    approve: (id) =>
      offers(id, "approve_knowledge")
        ? () => {
            settle(id, "approved");
          }
        : undefined,
    decline: (id) =>
      offers(id, "decline_knowledge")
        ? () => {
            settle(id, "declined");
          }
        : undefined,
  };
  const navigation = sampleNavigation(sharedFrame);
  return (
    <FrameWebBase.Provider value={sampleBases.web}>
      <TaskStory state="working" phone={phone} />
      <FocusedRequestView
        variant="drawer"
        phone={phone}
        request={request}
        actor={focusedQuill.actor}
        space={focusedResearchSpace}
        provenance={focusedQuill.provenance}
        navigation={navigation}
        knowledgeReview={knowledgeReview}
        onDecision={() => undefined}
        isDecisionAllowed={() => false}
      />
    </FrameWebBase.Provider>
  );
}

const meta = {
  title: "Spaces/Tasks/Task page/Knowledge batch",
  component: KnowledgeBatchStory,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof KnowledgeBatchStory>;

export default meta;
type Story = StoryObj<typeof meta>;

export const BatchInView: Story = {
  name: "Task page, a Knowledge batch in view",
  args: { openAll: true },
};

export const BatchInViewPhone: Story = {
  name: "Phone, a Knowledge batch in view",
  args: { openAll: true, phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const BatchPartlyDecided: Story = {
  name: "Task page, a Knowledge batch partly decided",
  args: {},
};

export const BatchPartlyDecidedPhone: Story = {
  name: "Phone, a Knowledge batch partly decided",
  args: { phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const BatchIncomplete: Story = {
  name: "Task page, a Knowledge batch with an incomplete proposal",
  args: { openAll: true, incomplete: true },
};

export const BatchIncompletePhone: Story = {
  name: "Phone, a Knowledge batch with an incomplete proposal",
  args: { openAll: true, incomplete: true, phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
