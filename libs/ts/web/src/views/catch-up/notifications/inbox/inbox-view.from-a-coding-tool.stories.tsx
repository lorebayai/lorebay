import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect } from "storybook/test";
import { useState } from "react";
import { routePath } from "../../../../routes";
import { sampleNavigation, sharedFrame } from "../../../../sample/frame";
import {
  type OwnAgentCase,
  type OwnAgentState,
  ownAgentApproval,
  ownAgentViewer,
} from "../../../../sample/inbox";
import { OwnAgentInboxStory } from "../../../../sample/inbox-story";
import {
  ownAgentStepUp,
  stepUpLinks,
  stepUpReceipt,
} from "../../../../sample/people-step-up";
import { StepUpView } from "../../../spaces/requests/step-up/step-up-view";

type Landing = "receipt" | "offline" | "read-only";

function OwnAgentStepUpStory({
  kind,
  state,
  phone = false,
  landed,
}: {
  kind: OwnAgentCase;
  state: OwnAgentState;
  phone?: boolean;
  landed?: Landing;
}) {
  const [approval, setApproval] = useState(() => ownAgentApproval(kind, state));
  const [recorded, setRecorded] = useState(landed === "receipt");
  const [inbox, setInbox] = useState(false);
  const [reconnected, setReconnected] = useState(false);
  const source = ownAgentStepUp(approval);
  const request = {
    ...source,
    openedFrom: "Claude Code",
    target: {
      title: sharedFrame.namespace.name,
      href: routePath("namespace", { namespace: source.namespace }),
    },
  };
  const inboxHref = `${stepUpLinks.inbox}?${new URLSearchParams({ namespace: request.namespace }).toString()}`;
  if (inbox)
    return (
      <OwnAgentInboxStory
        kind={kind}
        state={approval.state}
        landed={recorded ? "elsewhere" : undefined}
        phone={phone}
      />
    );
  return (
    <StepUpView
      view={
        recorded
          ? {
              state: "decided",
              request,
              receipt: {
                ...stepUpReceipt(
                  request,
                  kind === "create"
                    ? "Launch notes created"
                    : "Launch material shared",
                ),
                actor: {
                  name: ownAgentViewer.name,
                  initials: ownAgentViewer.initial,
                },
              },
            }
          : { state: "pending", request }
      }
      requestId={request.id}
      targetId={request.id}
      namespace={request.namespace}
      navigation={sampleNavigation(sharedFrame, (href) => {
        if (href === inboxHref) setInbox(true);
      })}
      phone={phone}
      canDecide={landed !== "read-only"}
      online={landed !== "offline" || reconnected}
      onRecovery={() => {
        setReconnected(true);
      }}
      inboxHref={inboxHref}
      onDecide={(decision) => {
        if (decision.requestId !== approval.id) return;
        if (decision.action === "declined")
          setApproval(ownAgentApproval(kind, "declined"));
        if (decision.action === "confirm") setRecorded(true);
      }}
      onRetract={() => undefined}
      onUndo={() => undefined}
      focusReceipt
    />
  );
}

const meta = {
  title: "Spaces/Requests/From a coding tool/Own agent approval",
  component: OwnAgentStepUpStory,
  parameters: { layout: "fullscreen" },
  args: { kind: "one", state: "waiting" },
} satisfies Meta<typeof OwnAgentStepUpStory>;
export default meta;
type Story = StoryObj<typeof meta>;

function story(
  name: string,
  phone = false,
  state: OwnAgentState = "waiting",
  kind: OwnAgentCase = "one",
  landed?: Landing,
): Story {
  return {
    name,
    args: { kind, state, phone, landed },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}

export const Open: Story = {
  ...story("Share launch material"),
  name: "Share launch material",
};
export const OpenPhone: Story = {
  ...story("Share launch material on a phone", true),
  name: "Share launch material on a phone",
};
export const Prepare: Story = {
  ...story("Create Launch notes", false, "waiting", "create"),
  name: "Create Launch notes",
};
export const PreparePhone: Story = {
  ...story("Create Launch notes on a phone", true, "waiting", "create"),
  name: "Create Launch notes on a phone",
};
export const Three: Story = {
  ...story("Three launch items", false, "waiting", "three"),
  name: "Three launch items",
};
export const ThreePhone: Story = {
  ...story("Three launch items on a phone", true, "waiting", "three"),
  name: "Three launch items on a phone",
};
export const Twelve: Story = {
  ...story("Twelve launch items", false, "waiting", "twelve"),
  name: "Twelve launch items",
};
export const TwelvePhone: Story = {
  ...story("Twelve launch items on a phone", true, "waiting", "twelve"),
  name: "Twelve launch items on a phone",
};
export const Declined: Story = {
  ...story("Product requests", false, "declined", "three"),
  name: "Product requests",
};
export const DeclinedPhone: Story = {
  ...story("Product requests on a phone", true, "declined", "three"),
  name: "Product requests on a phone",
};
export const Withdrawn: Story = {
  ...story("Product request withdrawn", false, "withdrawn"),
  name: "Product request withdrawn",
};
export const WithdrawnPhone: Story = {
  ...story("Product request withdrawn on a phone", true, "withdrawn"),
  name: "Product request withdrawn on a phone",
};
export const AlreadyDecided: Story = {
  ...story("Product request", false, "decided"),
  name: "Product request",
};
export const AlreadyDecidedPhone: Story = {
  ...story("Product request on a phone", true, "decided"),
  name: "Product request on a phone",
};
export const ThreeDecided: Story = {
  ...story("3 product requests", false, "decided", "three"),
  name: "3 product requests",
};
export const ThreeDecidedPhone: Story = {
  ...story("3 product requests on a phone", true, "decided", "three"),
  name: "3 product requests on a phone",
};
export const Decided: Story = {
  ...story("Decided", false, "waiting", "one", "receipt"),
  name: "Decided",
};
export const DecidedPhone: Story = {
  ...story("Decided on a phone", true, "waiting", "one", "receipt"),
  name: "Decided on a phone",
};
export const Offline: Story = {
  ...story("Offline", false, "waiting", "one", "offline"),
  name: "Offline",
};
export const OfflinePhone: Story = {
  ...story("Offline on a phone", true, "waiting", "one", "offline"),
  name: "Offline on a phone",
};
export const ReadOnly: Story = {
  ...story("Read only", false, "waiting", "one", "read-only"),
  name: "Read only",
};
export const ReadOnlyPhone: Story = {
  ...story("Read only on a phone", true, "waiting", "one", "read-only"),
  name: "Read only on a phone",
};

export const RecordsDecision: Story = {
  name: "Records a product decision",
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Share" }));
    await expect(
      await canvas.findByText("Launch material shared"),
    ).toBeVisible();
    const inbox = canvas.getByRole("link", { name: "Back to Inbox" });
    await expect(inbox).toHaveAttribute(
      "href",
      `${stepUpLinks.inbox}?namespace=rowanfield`,
    );
    await userEvent.click(inbox);
    await expect(
      await canvas.findByRole("heading", { name: "Inbox" }),
    ).toBeVisible();
  },
};
