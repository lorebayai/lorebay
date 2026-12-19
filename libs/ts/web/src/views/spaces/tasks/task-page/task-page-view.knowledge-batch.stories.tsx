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

function KnowledgeBatchStory({
  phone = false,
  openAll = false,
}: {
  phone?: boolean;
  openAll?: boolean;
}) {
  const [request, setRequest] = useState<Request>(() =>
    openAll ? allOpen(focusedKnowledgeBatch) : focusedKnowledgeBatch,
  );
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
  const open = (id: string) =>
    proposals.find((proposal) => proposal.id === id)?.state === "open";
  const knowledgeReview: KnowledgeReviewActions = {
    approve: (id) =>
      open(id)
        ? () => {
            settle(id, "approved");
          }
        : undefined,
    decline: (id) =>
      open(id)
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
