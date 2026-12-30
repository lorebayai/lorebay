import { flushSync } from "react-dom";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { Button } from "@lorebay/ui/button";
import { useContext, useEffect, useState } from "react";
import { expect, fn } from "storybook/test";
import { requiredFixture } from "../../../../sample/required-fixture";
import { readToEnd } from "../../../../sample/story-read-first";
import { world } from "@lorebay/ui/story-data";
import { sampleNavigation, sharedFrame } from "../../../../sample/frame";
import {
  admittedSampleDestination,
  intersectSampleRouteScope,
  SampleRouteScope,
  sampleRouteAddress,
} from "../../../../sample/sample-destination";
import {
  SpaceStoryDestination,
  useSpaceStorySession,
} from "../../../../sample/space-story-route";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  stepUpActor,
  stepUpLinks,
  stepUpQuestion,
  stepUpReceipt,
  stepUpRecords,
  stepUpResultAgentGone,
  stepUpRelay,
} from "../../../../sample/people-step-up";
import {
  decisionVersion,
  stepUpTermBinding,
  type StepUpDecision,
  type StepUpForm,
  type StepUpState,
} from "./model";
import { StepUpView } from "./step-up-view";

function pending(kind: keyof typeof stepUpRecords): StoryState {
  return { state: "pending", request: stepUpRecords[kind] };
}

type StoryState =
  Exclude<StepUpState, { state: "offline" }> | { state: "offline" };

function start(variant: string): StoryState {
  switch (variant) {
    case "gate":
      return pending("gate");
    case "long-text":
      return {
        state: "pending",
        request: {
          ...stepUpRecords.gate,
          claim: Array.from(
            { length: 24 },
            () => stepUpRecords.rule.claim,
          ).join("\n\n"),
        },
      };
    case "removal":
      return pending("removal");
    case "result":
    case "decline-result":
    case "change-result":
      return pending("result");
    case "change-result-gone":
      return { state: "pending", request: stepUpResultAgentGone };
    case "rule":
    case "decline-rule":
      return pending("rule");
    case "goal-change":
      return pending("goalChange");
    case "goal":
      return pending("goal");
    case "claimed":
    case "goal-evidence-revised":
      return pending("claimed");
    case "worst":
      return pending("worst");
    case "settled":
    case "settled-goal": {
      const goal = variant === "settled-goal";
      const request = goal ? stepUpRecords.goal : stepUpRecords.gate;
      return {
        state: "decided",
        request,
        receipt: stepUpReceipt(
          request,
          goal ? "Goal confirmed achieved" : "Payment approved",
        ),
      };
    }
    case "withdrawn":
      return {
        state: "withdrawn",
        target: stepUpQuestion.target,
        detail: "The task ended.",
      };
    case "stale":
      return {
        state: "stale",
        target: stepUpRecords.result.target,
        detail:
          "Nothing was recorded. The result is at version 3. The answer was for version 2.",
      };
    case "not-me":
    case "taken-back":
    case "reopened":
      return {
        state: variant === "not-me" ? "relayed" : variant,
        question: stepUpQuestion,
        relay: stepUpRelay,
      };
    case "loading":
      return { state: "loading" };
    case "offline":
      return { state: "offline" };
    case "not-yours":
    case "not-found":
    case "no-access":
      return { state: variant };
    default:
      return pending("gate");
  }
}

const firstForm: Readonly<Record<string, StepUpForm>> = {
  "decline-result": "decline",
  "decline-rule": "decline",
  "change-result": "changes",
  "change-result-gone": "changes",
};

const outcomes = {
  gate: { confirm: "Payment approved", declined: "Payment declined" },
  removal: { confirm: "Priya Nair removed", declined: "Removal declined" },
  result: { confirm: "Accepted version 2", declined: "Result declined" },
  rule: { confirm: "Rule approved", declined: "Rule change declined" },
  "goal-change": {
    confirm: "Goal change approved",
    declined: "Goal change declined",
  },
  goal: { confirm: "Goal confirmed achieved", declined: "Goal stays open" },
};

function StepUpStory({
  variant,
  phone = false,
  onDecision,
}: {
  variant: string;
  phone?: boolean;
  onDecision?: (decision: StepUpDecision) => void;
}) {
  const parentBase = useContext(FrameWebBase);
  const scope = useContext(SampleRouteScope);
  const [view, setView] = useState(() => start(variant));
  const [reconnected, setReconnected] = useState(false);
  const session = useSpaceStorySession();
  const [visit, setVisit] = useState<{ href: string; opening: typeof scope }>();
  const destinationScope = intersectSampleRouteScope(scope, visit?.opening);
  function openPublished(href: string) {
    const target = sampleRouteAddress(parentBase, href, scope);
    if (target && admittedSampleDestination(target.href, scope, { session })) {
      setVisit({ href: target.href, opening: scope });
    }
  }
  const navigation = sampleNavigation(
    { ...sharedFrame, ...scope },
    openPublished,
    variant !== "read-only",
  );
  const original = start(variant);
  const request =
    "request" in view
      ? view.request
      : "question" in view
        ? view.question
        : "request" in original
          ? original.request
          : stepUpQuestion;
  const target = "target" in view ? view.target : request.target;
  const namespace = request.namespace;
  const spaceId = target.spaceId;
  const spaceSlug = world.spaces.find(({ id }) => id === spaceId)?.id;

  useEffect(() => {
    if (view.state !== "taken-back") return;
    const timer = window.setTimeout(() => {
      setView((current) =>
        current.state === "taken-back"
          ? { ...current, state: "reopened" }
          : current,
      );
    }, 10000);
    return () => {
      window.clearTimeout(timer);
    };
  }, [view]);

  function decide(decision: StepUpDecision) {
    onDecision?.(decision);
    setView((current) => {
      if (
        current.state === "reopened" &&
        decision.action === "answered" &&
        current.question.id === decision.requestId
      ) {
        const answer = decision.answer;
        const words =
          "text" in answer
            ? answer.text
            : current.question.options.find(({ id }) => answer.optionId === id)
                ?.label;
        if (!words) return current;
        return {
          ...current,
          state: "answered",
          receipt: {
            title: `Answered · ${words}`,
            actor: stepUpActor,
            channel: decision.channel,
            time: "10:42 AM",
          },
        };
      }

      if (
        current.state !== "pending" ||
        current.request.id !== decision.requestId ||
        decision.action === "answered" ||
        decision.version !== decisionVersion(current.request.subject) ||
        (current.request.subject.kind === "goal-change" &&
          decision.termsVersion !== current.request.subject.termsVersion)
      )
        return current;
      const { request } = current;
      const title =
        decision.action === "changes"
          ? "Changes requested"
          : request.subject.kind === "own-agent"
            ? undefined
            : outcomes[request.subject.kind][decision.action];
      if (!title) return current;
      return {
        state: "decided",
        request,
        receipt: {
          ...stepUpReceipt(request, title, decision.reason),
          channel: decision.channel,
        },
      };
    });
  }

  if (
    visit &&
    admittedSampleDestination(visit.href, destinationScope, { session })
  ) {
    return (
      <SampleRouteScope.Provider value={destinationScope}>
        <SpaceStoryDestination
          href={visit.href}
          session={session}
          phone={phone}
          navigate={(href) => {
            if (
              admittedSampleDestination(href, destinationScope, { session })
            ) {
              setVisit({ href, opening: destinationScope });
            }
          }}
          onBack={() => {
            setVisit(undefined);
          }}
        />
      </SampleRouteScope.Provider>
    );
  }
  return (
    <>
      {variant === "goal-evidence-revised" &&
        view.state === "pending" &&
        view.request.subject.kind === "goal" &&
        view.request.subject.revision ===
          stepUpRecords.claimed.subject.revision && (
          <Button
            onClick={() => {
              setView(pending("claimedRevised"));
            }}
          >
            Load revised evidence
          </Button>
        )}
      <StepUpView
        view={
          view.state === "offline"
            ? {
                ...view,
                onRetry: () => {
                  setView(start("default"));
                },
              }
            : view
        }
        requestId={request.id}
        targetId={target.objectId ?? request.id}
        namespace={namespace}
        spaceId={spaceId}
        spaceSlug={spaceSlug}
        navigation={navigation}
        phone={phone}
        canDecide={variant !== "read-only"}
        online={
          view.state !== "offline" &&
          (variant !== "offline-cached" || reconnected)
        }
        initialForm={firstForm[variant]}
        inboxHref={stepUpLinks.inbox}
        onRecovery={
          variant === "offline-cached"
            ? () => {
                setReconnected(true);
              }
            : undefined
        }
        onDecide={decide}
        onRetract={({ requestId, decisionId }) => {
          setView((current) =>
            current.state === "relayed" &&
            current.question.id === requestId &&
            current.relay.decisionId === decisionId
              ? { ...current, state: "taken-back" }
              : current,
          );
        }}
        onUndo={({ requestId, decisionId }) => {
          setView((current) =>
            current.state === "taken-back" &&
            current.question.id === requestId &&
            current.relay.decisionId === decisionId
              ? { ...current, state: "relayed" }
              : current,
          );
        }}
      />
    </>
  );
}

const meta = {
  title: "Spaces/Requests/From a coding tool/Step-up decisions",
  component: StepUpStory,
  parameters: { layout: "fullscreen" },
  args: { variant: "gate" },
  render: (args) => <StepUpStory key={args.variant} {...args} />,
} satisfies Meta<typeof StepUpStory>;
export default meta;
type Story = StoryObj<typeof meta>;
function story(variant: string, phone = false): Story {
  return {
    args: { variant, phone },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}
export const Default: Story = { ...story("default"), name: "Step-up decision" };
export const DefaultPhone: Story = {
  ...story("default", true),
  name: "Step-up decision on a phone",
};
export const Phone: Story = { ...story("default", true), name: "Phone" };
export const AGateApprovalOnTheStepUpPage: Story = {
  ...story("gate"),
  name: "Gate approval",
};
export const AGateApprovalOnTheStepUpPagePhone: Story = {
  ...story("gate", true),
  name: "Gate approval on a phone",
};
export const LongText: Story = {
  ...story("long-text"),
  name: "Long text",
};
export const LongTextPhone: Story = {
  ...story("long-text", true),
  name: "Long text · phone",
};
export const ApproveAMemberRemoval: Story = {
  ...story("removal"),
  name: "Approve a member removal",
};
export const ApproveAMemberRemovalPhone: Story = {
  ...story("removal", true),
  name: "Approve a member removal on a phone",
};
export const AcceptVersion2: Story = {
  ...story("result"),
  name: "Accept version 2",
};
export const AcceptVersion2Phone: Story = {
  ...story("result", true),
  name: "Accept version 2 on a phone",
};
export const RequestResultChanges: Story = {
  ...story("change-result"),
  name: "Request result changes",
};
export const RequestResultChangesPhone: Story = {
  ...story("change-result", true),
  name: "Request result changes on a phone",
};
export const RequestResultChangesGone: Story = {
  ...story("change-result-gone"),
  name: "Request result changes, agent gone",
};
export const RequestResultChangesGonePhone: Story = {
  ...story("change-result-gone", true),
  name: "Request result changes, agent gone on a phone",
};
export const DeclineAResult: Story = {
  ...story("decline-result"),
  name: "Decline a result",
};
export const DeclineAResultPhone: Story = {
  ...story("decline-result", true),
  name: "Decline a result on a phone",
};
export const RuleChange: Story = { ...story("rule"), name: "Rule change" };
export const RuleChangePhone: Story = {
  ...story("rule", true),
  name: "Rule change on a phone",
};
export const DeclineARuleChange: Story = {
  ...story("decline-rule"),
  name: "Decline a Rule change",
};
export const DeclineARuleChangePhone: Story = {
  ...story("decline-rule", true),
  name: "Decline a Rule change on a phone",
};
export const GoalConfirmation: Story = {
  ...story("goal"),
  name: "Goal confirmation",
};
export const GoalConfirmationPhone: Story = {
  ...story("goal", true),
  name: "Goal confirmation on a phone",
};
export const ReviewChecksAndConfirm: Story = {
  ...story("claimed"),
  name: "Review checks & confirm",
};
export const ReviewChecksAndConfirmPhone: Story = {
  ...story("claimed", true),
  name: "Review checks & confirm on a phone",
};
export const AlreadyDecided: Story = {
  ...story("settled"),
  name: "Already decided",
};
export const AlreadyDecidedPhone: Story = {
  ...story("settled", true),
  name: "Already decided on a phone",
};
export const NotYours: Story = { ...story("not-yours"), name: "Not yours" };
export const NotYoursPhone: Story = {
  ...story("not-yours", true),
  name: "Not yours on a phone",
};
export const Withdrawn: Story = { ...story("withdrawn"), name: "Withdrawn" };
export const WithdrawnPhone: Story = {
  ...story("withdrawn", true),
  name: "Withdrawn on a phone",
};
export const Stale: Story = { ...story("stale"), name: "Stale" };
export const StalePhone: Story = {
  ...story("stale", true),
  name: "Stale on a phone",
};
export const NotMe: Story = { ...story("not-me"), name: "Not me" };
export const NotMePhone: Story = {
  ...story("not-me", true),
  name: "Not me on a phone",
};
export const TakenBack: Story = { ...story("taken-back"), name: "Taken back" };
export const TakenBackPhone: Story = {
  ...story("taken-back", true),
  name: "Taken back on a phone",
};
export const Reopened: Story = { ...story("reopened"), name: "Open question" };
export const ReopenedPhone: Story = {
  ...story("reopened", true),
  name: "Open question on a phone",
};
export const WorstCase: Story = {
  ...story("worst"),
  name: "Long names and evidence",
};
export const WorstCasePhone: Story = {
  ...story("worst", true),
  name: "Long names and evidence on a phone",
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
export const OfflineCached: Story = {
  ...story("offline-cached"),
  name: "Offline · request already loaded",
};
export const OfflineCachedPhone: Story = {
  ...story("offline-cached", true),
  name: "Offline · request already loaded on a phone",
};
export const ReadOnly: Story = { ...story("read-only"), name: "Read only" };
export const ReadOnlyPhone: Story = {
  ...story("read-only", true),
  name: "Read only on a phone",
};
export const GoalCheckChange: Story = {
  ...story("goal-change"),
  name: "Goal check change",
};
export const GoalCheckChangePhone: Story = {
  ...story("goal-change", true),
  name: "Goal check change on a phone",
};
export const RevisedGoalEvidence: Story = {
  ...story("goal-evidence-revised"),
  name: "Goal confirmation · revised evidence",
};
export const RevisedGoalEvidencePhone: Story = {
  ...story("goal-evidence-revised", true),
  name: "Goal confirmation · revised evidence on a phone",
};

export const GateApprovalRecorded: Story = {
  ...story("gate"),
  name: "Record the gate approval",
  args: { variant: "gate", onDecision: fn() },
  play: async ({ args, canvas }) => {
    await expect(
      canvas.getByText("Tide can send the October print order."),
    ).toBeVisible();
    await readToEnd(canvas);
    const approve = await canvas.findByRole("button", {
      name: /Approve .*Tidewater Print/,
    });
    flushSync(() => {
      approve.click();
      approve.click();
    });
    await expect(args.onDecision).toHaveBeenCalledTimes(1);
    await expect(args.onDecision).toHaveBeenCalledWith(
      expect.objectContaining({
        requestId: stepUpRecords.gate.id,
        action: "confirm",
        operation: "approve_request",
        binding: stepUpTermBinding(stepUpRecords.gate.subject),
        channel: "on the step-up page, opened from Claude Code",
      }),
    );
    await expect(await canvas.findByRole("status")).toHaveTextContent(
      "Payment approved",
    );
    await expect(canvas.getByText(/opened from Claude Code/)).toBeVisible();
  },
};

export const GateApprovalWithheld: Story = {
  ...story("gate"),
  name: "Gate approval when the target route is withheld",
  render: (args) => (
    <SampleRouteScope.Provider
      value={{ restrictedTo: ["step_up_link", "inbox"] }}
    >
      <StepUpStory {...args} />
    </SampleRouteScope.Provider>
  ),
  play: async ({ canvas }) => {
    await expect(
      canvas.queryByRole("button", { name: /Approve .*Tidewater Print/ }),
    ).not.toBeInTheDocument();
    await expect(
      canvas.queryByText("Tide can send the October print order."),
    ).not.toBeInTheDocument();
  },
};

export const GoalAlreadyDecided: Story = {
  ...story("settled-goal"),
  name: "Goal confirmation already recorded",
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole("status")).toHaveTextContent(
      "Goal confirmed achieved",
    );
  },
};

export const GoalAlreadyDecidedPhone: Story = {
  ...story("settled-goal", true),
  name: "Goal confirmation already recorded on a phone",
  play: GoalAlreadyDecided.play,
};

const mount = "/preview/team";
const goal = requiredFixture(
  stepUpRecords.gate.target.href,
  "the gate’s goal address",
);
function mountedGate(args: Parameters<typeof StepUpStory>[0]) {
  return (
    <FrameWebBase.Provider value={mount}>
      <SampleRouteScope.Provider
        value={{ restrictedTo: ["step_up_link", "inbox", "goal"] }}
      >
        <StepUpStory {...args} />
      </SampleRouteScope.Provider>
    </FrameWebBase.Provider>
  );
}

export const ReturnToScopedInbox: Story = {
  ...story("settled"),
  name: "Return to the scoped Inbox from Step-up",
  render: mountedGate,
  play: async ({ canvas, userEvent }) => {
    const link = canvas.getByRole("link", { name: "Back to Inbox" });
    await expect(link).toHaveAttribute(
      "href",
      mount + "/inbox?namespace=rowanfield",
    );
    let intercepted = true;
    link.ownerDocument.addEventListener(
      "click",
      (event) => {
        intercepted = event.defaultPrevented;
        event.preventDefault();
      },
      { once: true },
    );
    link.dispatchEvent(
      new MouseEvent("click", {
        bubbles: true,
        cancelable: true,
        ctrlKey: true,
      }),
    );
    await expect(intercepted).toBe(false);
    await expect(
      canvas.getByRole("heading", { name: "Already decided" }),
    ).toBeVisible();
    await userEvent.click(link);
    await expect(
      await canvas.findByRole("heading", { name: "Inbox" }),
    ).toBeVisible();
  },
};

export const OpenScopedGoalFromGate: Story = {
  ...story("gate"),
  name: "Open the gate’s goal from Step-up",
  render: mountedGate,
  play: async ({ canvas, userEvent }) => {
    const link = canvas.getByRole("link", { name: "Crew launch" });
    await expect(link).toHaveAttribute("href", mount + goal);
    await userEvent.click(link);
    await expect(
      await canvas.findByRole("heading", { name: "Crew launch" }),
    ).toBeVisible();
    await expect(
      canvas.queryByRole("link", { name: "Tasks" }),
    ).not.toBeInTheDocument();
  },
};
