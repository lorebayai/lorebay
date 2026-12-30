import { englishTranslator } from "../../../../sample/translator";
import { Button } from "@lorebay/ui/button";
import { SlotPlaceholder } from "@lorebay/ui/slot-placeholder";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, waitFor, within } from "storybook/test";
import { useContext, useState, type ReactNode } from "react";
import { flushSync } from "react-dom";
import { isReleased } from "../../../../capabilities";
import type { RouteId } from "../../../../routes";
import {
  everySurface,
  sampleNavigation,
  sharedFrame,
} from "../../../../sample/frame";
import { mountedStoryFrame } from "../../../../sample/frame-search";
import { readToEnd } from "../../../../sample/story-read-first";
import {
  ownAgentApprove,
  type OwnAgentCase,
  type OwnAgentState,
} from "../../../../sample/inbox";
import {
  OwnAgentInbox,
  useOwnAgentDecisionStory,
} from "../../../../sample/inbox-story";
import { ownAgentStepUp, stepUpLinks } from "../../../../sample/people-step-up";
import {
  personalSpaceData,
  personalSpaceNamespace,
} from "../../../../sample/personal-space";
import {
  intersectSampleRouteScope,
  packageRouteAddress,
  SampleRouteScope,
} from "../../../../sample/sample-destination";
import { FrameWebBase } from "../../../../shell/app-frame";
import { routeIsVisible } from "../../../../shell/route-navigation";
import { stepUpChannel } from "../../../spaces/requests/step-up/model";
import { StepUpView } from "../../../spaces/requests/step-up/step-up-view";

type Landing = "receipt" | "offline" | "read-only";
const channel = stepUpChannel(englishTranslator, "Claude Code");

function OwnAgentStepUpStory({
  kind,
  state,
  phone = false,
  landed,
  webBase: suppliedBase,
  staleCreation,
  inboxPaneDetails,
}: {
  kind: OwnAgentCase;
  state: OwnAgentState;
  phone?: boolean;
  landed?: Landing;
  webBase?: string;
  staleCreation?: boolean;
  inboxPaneDetails?: ReactNode;
}) {
  const parentBase = useContext(FrameWebBase);
  const webBase = suppliedBase ?? parentBase;
  const scope = intersectSampleRouteScope(useContext(SampleRouteScope));
  const owner = useOwnAgentDecisionStory(
    kind,
    landed === "receipt" ? "decided" : state,
    { channel: landed === "receipt" ? channel : undefined },
  );
  const { approval, kind: boundKind, namespace, personal } = owner;
  const [visit, setVisit] = useState<{ href: string; scope: typeof scope }>();
  const [reconnected, setReconnected] = useState(false);
  const retainedScope = intersectSampleRouteScope(scope, visit?.scope);
  const namespaceFrame =
    boundKind === "create" ? personal.personalNamespace : sharedFrame.namespace;
  const request = ownAgentStepUp(approval, namespace, namespaceFrame.name);
  const inboxHref = `${stepUpLinks.inbox}?${new URLSearchParams({ namespace }).toString()}`;
  const frame = {
    ...sharedFrame,
    ...scope,
    namespace: namespaceFrame,
    spaces: boundKind === "create" ? [] : sharedFrame.spaces,
    onNavigate: (href: string) => {
      if (href === inboxHref) setVisit({ href, scope });
    },
  };
  const mounted = mountedStoryFrame(frame, webBase);
  const navigation = sampleNavigation(frame, mounted.onNavigate);
  const inbox =
    visit?.href === inboxHref &&
    packageRouteAddress(visit.href, retainedScope)?.id === "inbox";
  const canDecide =
    landed !== "read-only" &&
    (boundKind !== "create" || isReleased("personal_spaces", scope.released));
  const result = approval.receipt;
  const approve = ownAgentApprove(boundKind, approval.title);

  return (
    <FrameWebBase.Provider value={webBase}>
      {inbox ? (
        <SampleRouteScope.Provider value={retainedScope}>
          <OwnAgentInbox
            owner={owner}
            phone={phone}
            inboxPaneDetails={inboxPaneDetails}
          />
        </SampleRouteScope.Provider>
      ) : (
        <>
          {staleCreation && !personal.personalSettings && (
            <Button
              onClick={() =>
                personal.setPersonalSettings(() => ({
                  ...personalSpaceData("Earlier draft"),
                  deleted: true,
                }))
              }
            >
              Refresh the personal namespace
            </Button>
          )}
          <StepUpView
            view={
              result && approval.state !== "withdrawn"
                ? {
                    state: "decided",
                    request,
                    receipt: {
                      title: result.words,
                      actor: {
                        name: result.actor,
                        initials: personal.personalNamespace.initial,
                      },
                      channel: result.channel,
                      time: result.time,
                      detail: owner.declineReason,
                    },
                  }
                : { state: "pending", request }
            }
            requestId={request.id}
            targetId={request.id}
            namespace={namespace}
            navigation={navigation}
            phone={phone}
            canDecide={canDecide}
            online={landed !== "offline" || reconnected}
            onRecovery={() => {
              setReconnected(true);
            }}
            inboxHref={inboxHref}
            inboxPaneDetails={inboxPaneDetails}
            approveLabel={approve.label}
            approveAccessibleName={approve.accessibleName}
            refusal={
              owner.error && {
                message: owner.error.words,
                attempt: owner.error.attempt,
              }
            }
            onDecide={(decision) => {
              if (
                !canDecide ||
                !routeIsVisible(navigation, "step_up_link") ||
                !routeIsVisible(navigation, "namespace")
              )
                return;
              if (
                decision.action === "declined" ||
                decision.action === "confirm"
              )
                owner.decide(
                  decision.requestId,
                  decision.action === "confirm" ? "Approved" : "Declined",
                  decision.channel,
                  decision.reason,
                );
            }}
            onRetract={() => undefined}
            onUndo={() => undefined}
            focusReceipt
          />
        </>
      )}
    </FrameWebBase.Provider>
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
type PlayContext = Parameters<NonNullable<Story["play"]>>[0];

function receiptMatching(canvas: PlayContext["canvas"], pattern: RegExp) {
  return canvas.getByText(
    (_content, node) =>
      node?.tagName === "SPAN" &&
      node.parentElement?.getAttribute("role") === "status" &&
      pattern.test(node.textContent),
  );
}

function findReceiptMatching(canvas: PlayContext["canvas"], pattern: RegExp) {
  return canvas.findByText(
    (_content, node) =>
      node?.tagName === "SPAN" &&
      node.parentElement?.getAttribute("role") === "status" &&
      pattern.test(node.textContent),
  );
}

async function checkReceipt(
  canvas: PlayContext["canvas"],
  decidedIn: string,
  outcome = "Launch material shared",
) {
  const receipt = await canvas.findByRole("status");
  await expect(receipt).toBeVisible();
  await expect(receipt).toHaveTextContent(
    `${outcome} · Approved by Elena Ortiz ${decidedIn} · 10:42 AM`,
  );
}

async function checkLorebayReceipt({ canvas }: PlayContext) {
  await checkReceipt(canvas, "in Lorebay");
  await expect(canvas.getByText("R-60")).toBeVisible();
}

async function checkThreeItemReceipt(context: PlayContext) {
  await checkLorebayReceipt(context);
  await expect(
    context.canvas.getByRole("heading", { name: "Share 3 launch items" }),
  ).toBeVisible();
  await expect(
    context.canvas.getByText("Crew FAQ, Launch email, Fleet email"),
  ).toBeVisible();
}

async function checkCodingToolReceipt({ canvas }: PlayContext) {
  await checkReceipt(canvas, channel);
  await expect(canvas.getByText("R-60")).toBeVisible();
}

const staleCreationMessage = "This space changed. The request is still open.";

async function checkApprove(
  canvas: PlayContext["canvas"],
  label: string,
  title: string,
) {
  const name = `${label}: ${title}`;
  if (!canvas.queryByRole("button", { name })) await readToEnd(canvas);
  const button = await canvas.findByRole("button", { name });
  await expect(within(button).getByText(label, { exact: true })).toBeVisible();
  return button;
}

async function checkRefusal(
  canvas: PlayContext["canvas"],
  approve: HTMLElement,
) {
  const alert = await canvas.findByRole("alert");
  await expect(alert).toHaveTextContent(staleCreationMessage);
  await expect(canvas.getByRole("main")).toContainElement(alert);
  await expect(
    Boolean(
      alert.compareDocumentPosition(approve) & Node.DOCUMENT_POSITION_FOLLOWING,
    ),
  ).toBe(true);
  await expect(canvas.getAllByText(staleCreationMessage)).toHaveLength(1);
  await expect(approve).toBeInTheDocument();
  await expect(approve).toBeEnabled();
  await expect(approve).not.toHaveAttribute("aria-disabled");
  await expect(approve).toHaveFocus();
  const decline = canvas.getByRole("button", { name: "Decline…" });
  await expect(decline).toBeEnabled();
  await expect(decline).not.toHaveAttribute("aria-disabled");
  return alert;
}

function approvePlay(label: string, title: string): NonNullable<Story["play"]> {
  return async ({ canvas }) => {
    await checkApprove(canvas, label, title);
  };
}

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
  play: approvePlay("Approve", "Share the Crew FAQ"),
};
export const OpenPhone: Story = {
  ...story("Share launch material on a phone", true),
  name: "Share launch material on a phone",
  play: approvePlay("Approve", "Share the Crew FAQ"),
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
  play: approvePlay("Approve 3 items", "Share 3 launch items"),
};
export const ThreePhone: Story = {
  ...story("Three launch items on a phone", true, "waiting", "three"),
  name: "Three launch items on a phone",
  play: approvePlay("Approve 3 items", "Share 3 launch items"),
};
export const Twelve: Story = {
  ...story("Twelve launch items", false, "waiting", "twelve"),
  name: "Twelve launch items",
  args: {
    kind: "twelve",
    state: "waiting",
    inboxPaneDetails: (
      <SlotPlaceholder name="inboxPaneDetails" layout="block" />
    ),
  },
  play: approvePlay("Approve 12 items", "Share 12 launch items"),
};
export const TwelvePhone: Story = {
  ...story("Twelve launch items on a phone", true, "waiting", "twelve"),
  name: "Twelve launch items on a phone",
  args: { ...Twelve.args, phone: true },
  play: approvePlay("Approve 12 items", "Share 12 launch items"),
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
  play: checkLorebayReceipt,
};
export const AlreadyDecidedPhone: Story = {
  ...story("Product request on a phone", true, "decided"),
  name: "Product request on a phone",
  play: checkLorebayReceipt,
};
export const ThreeDecided: Story = {
  ...story("3 product requests", false, "decided", "three"),
  name: "3 product requests",
  play: checkThreeItemReceipt,
};
export const ThreeDecidedPhone: Story = {
  ...story("3 product requests on a phone", true, "decided", "three"),
  name: "3 product requests on a phone",
  play: checkThreeItemReceipt,
};
export const Decided: Story = {
  ...story("Decided", false, "waiting", "one", "receipt"),
  name: "Decided",
  play: checkCodingToolReceipt,
};
export const DecidedPhone: Story = {
  ...story("Decided on a phone", true, "waiting", "one", "receipt"),
  name: "Decided on a phone",
  play: checkCodingToolReceipt,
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

async function followInbox({ canvas, userEvent }: PlayContext, href: string) {
  const inbox = canvas.getByRole("link", { name: "Back to Inbox" });
  await expect(inbox).toHaveAttribute("href", href);
  await userEvent.click(inbox);
  await expect(
    await canvas.findByRole("heading", { name: "Inbox" }),
  ).toBeVisible();
}

export const RecordsDecision: Story = {
  name: "Records a product decision",
  play: async (context) => {
    const { canvas, userEvent } = context;
    await expect(canvas.getByText("Rowanfield", { exact: true })).toBeVisible();
    await expect(canvas.getByText(/R-60/)).toBeVisible();
    await userEvent.click(
      await checkApprove(canvas, "Approve", "Share the Crew FAQ"),
    );
    await checkCodingToolReceipt(context);
    await expect(canvas.getByText("Rowanfield", { exact: true })).toBeVisible();
    await followInbox(context, `${stepUpLinks.inbox}?namespace=rowanfield`);
    await expect(await canvas.findByText(/R-60/)).toBeVisible();
    await expect(
      receiptMatching(
        canvas,
        /Launch material shared.*Elena Ortiz.*on the step-up page.*Claude Code.*10:42/,
      ),
    ).toBeVisible();
  },
};

const withoutPersonalSpaces = new Set(
  [...everySurface].filter((surface) => surface !== "personal_spaces"),
);

export const CreationWithheld: Story = {
  name: "Open a creation approval when personal spaces are unavailable",
  render: () => (
    <SampleRouteScope.Provider value={{ released: withoutPersonalSpaces }}>
      <OwnAgentStepUpStory kind="create" state="waiting" />
    </SampleRouteScope.Provider>
  ),
  play: async (context) => {
    const { canvas, canvasElement, userEvent } = context;
    await expect(canvas.getByText("This request is read-only.")).toBeVisible();
    await followInbox(context, "/inbox?namespace=elena");
    const approve = await canvas.findByRole("button", {
      name: "Approve: Create Launch notes",
    });
    await expect(approve).toBeDisabled();
    await expect(
      canvas.getByText("Creating a personal space is unavailable here."),
    ).toBeVisible();
    await expect(canvas.getByText(/R-61/)).toBeVisible();
    const decline = canvas.getByRole("button", { name: "Decline…" });
    await expect(decline).toBeEnabled();
    await userEvent.click(decline);
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "Decline request" }),
    );
    await expect(
      await findReceiptMatching(
        canvas,
        /Declined by Elena Ortiz · Nothing created · Harbor told/,
      ),
    ).toBeVisible();
    await expect(
      canvas.queryByText(/Launch notes created/),
    ).not.toBeInTheDocument();
  },
};

function RevokedCreation() {
  const [released, setReleased] = useState(everySurface);
  return (
    <SampleRouteScope.Provider value={{ released }}>
      <div
        onClick={(event) => {
          if (
            event.target instanceof Element &&
            event.target.closest(
              'button[aria-label="Approve: Create Launch notes"]',
            )
          ) {
            flushSync(() => {
              setReleased(withoutPersonalSpaces);
            });
          }
        }}
      >
        {released === withoutPersonalSpaces && (
          <Button
            onClick={() => {
              setReleased(everySurface);
            }}
          >
            Restore personal spaces
          </Button>
        )}
        <OwnAgentStepUpStory kind="create" state="waiting" />
      </div>
    </SampleRouteScope.Provider>
  );
}

export const RefusesRevokedCreation: Story = {
  name: "Refuse a creation approval after personal spaces are withheld",
  render: () => <RevokedCreation />,
  play: async (context) => {
    const { canvas, userEvent } = context;
    await followInbox(context, "/inbox?namespace=elena");
    const approve = await canvas.findByRole("button", {
      name: "Approve: Create Launch notes",
    });
    await expect(approve).toBeEnabled();
    await userEvent.click(approve);
    const pane = within(
      canvas.getByRole("region", { name: "Selected record" }),
    );
    await expect(
      await pane.findByText(
        "Launch notes wasn’t created. The request is still open.",
      ),
    ).toBeVisible();
    await expect(
      canvas.getByRole("button", { name: "Approve: Create Launch notes" }),
    ).toBeDisabled();
    await expect(canvas.getByText(/R-61/)).toBeVisible();
    await expect(
      canvas.queryByText(/Launch notes created/),
    ).not.toBeInTheDocument();
    await userEvent.click(
      canvas.getByRole("button", { name: "Restore personal spaces" }),
    );
    await userEvent.click(canvas.getByRole("link", { name: "Spaces" }));
    await expect(
      await canvas.findByRole("heading", { name: /no spaces yet/i }),
    ).toBeVisible();
  },
};

export const CreatesSpace: Story = {
  ...story(
    "Create Launch notes from a mounted coding tool",
    false,
    "waiting",
    "create",
  ),
  name: "Create Launch notes from a mounted coding tool",
  render: (args) => (
    <FrameWebBase.Provider value="/rowanfield">
      <OwnAgentStepUpStory {...args} />
    </FrameWebBase.Provider>
  ),
  play: async (context) => {
    const { canvas, userEvent } = context;
    await expect(
      canvas.getAllByText(personalSpaceNamespace.name, { exact: true })[0],
    ).toBeVisible();
    await expect(canvas.getByText(/R-61/)).toBeVisible();
    await userEvent.click(
      await checkApprove(canvas, "Approve", "Create Launch notes"),
    );
    await checkReceipt(canvas, channel, "Launch notes created");
    await expect(
      canvas.getAllByText(personalSpaceNamespace.name, { exact: true })[0],
    ).toBeVisible();
    await followInbox(context, "/rowanfield/inbox?namespace=elena");
    await expect(await canvas.findByText(/R-61/)).toBeVisible();
    await expect(
      receiptMatching(
        canvas,
        /Launch notes created.*Elena Ortiz.*on the step-up page.*Claude Code.*10:42/,
      ),
    ).toBeVisible();
    const spaces = canvas.getByRole("link", { name: "Spaces" });
    await expect(spaces).toHaveAttribute("href", "/rowanfield/elena");
    await userEvent.click(spaces);
    await expect(
      await canvas.findByRole("heading", { name: "Launch notes" }),
    ).toBeVisible();
    await userEvent.click(canvas.getByRole("combobox", { name: "Tool" }));
    await userEvent.click(
      await within(context.canvasElement.ownerDocument.body).findByRole(
        "option",
        { name: "Cursor" },
      ),
    );
    await expect(
      await canvas.findByText(/join my Lorebay space launch-notes/),
    ).toHaveTextContent("/elena with code launch-notes-48q.");
    const inbox = canvas.getByRole("link", { name: "Inbox" });
    await userEvent.click(inbox);
    await expect(await canvas.findByText(/R-61/)).toBeVisible();
    await expect(
      receiptMatching(canvas, /Launch notes created.*Elena Ortiz/),
    ).toBeVisible();
  },
};

export const RefusesStaleCreation: Story = {
  ...story(
    "Refuse an outdated Launch notes approval",
    false,
    "waiting",
    "create",
  ),
  name: "Refuse an outdated Launch notes approval",
  args: { kind: "create", state: "waiting", staleCreation: true },
  play: async (context) => {
    const { canvas, canvasElement, userEvent } = context;
    await userEvent.click(
      canvas.getByRole("button", { name: "Refresh the personal namespace" }),
    );
    const approve = await checkApprove(
      canvas,
      "Approve",
      "Create Launch notes",
    );
    await userEvent.click(approve);
    const firstAlert = await checkRefusal(canvas, approve);
    await userEvent.click(approve);
    await waitFor(async () => {
      await expect(firstAlert).not.toBeInTheDocument();
    });
    await checkRefusal(canvas, approve);
    const decline = canvas.getByRole("button", { name: "Decline…" });
    await userEvent.click(decline);
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "Keep request open" }),
    );
    await waitFor(async () => {
      await expect(decline).toHaveFocus();
    });
    await followInbox(context, "/inbox?namespace=elena");
    const pane = within(
      await canvas.findByRole("region", { name: "Selected record" }),
    );
    await expect(
      await checkApprove(pane, "Approve", "Create Launch notes"),
    ).toBeEnabled();
    await expect(pane.getByRole("alert")).toHaveTextContent(
      staleCreationMessage,
    );
    await expect(canvas.getByText(/R-61/)).toBeVisible();
    await expect(
      canvas.queryByText(/Launch notes created/),
    ).not.toBeInTheDocument();
    await userEvent.click(canvas.getByRole("link", { name: "Spaces" }));
    await expect(
      await canvas.findByRole("heading", { name: /no spaces yet/i }),
    ).toBeVisible();
  },
};

export const RefusesStaleCreationPhone: Story = {
  ...story(
    "Refuse an outdated Launch notes approval on a phone",
    true,
    "waiting",
    "create",
  ),
  name: "Refuse an outdated Launch notes approval on a phone",
  args: { kind: "create", state: "waiting", phone: true, staleCreation: true },
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: "Refresh the personal namespace" }),
    );
    const approve = await checkApprove(
      canvas,
      "Approve",
      "Create Launch notes",
    );
    await userEvent.click(approve);
    const alert = await checkRefusal(canvas, approve);
    const decline = canvas.getByRole("button", { name: "Decline…" });
    const backToInbox = canvas.getByRole("link", { name: "Back to Inbox" });
    for (const element of [alert, approve, decline, backToInbox]) {
      const rect = element.getBoundingClientRect();
      await expect(Math.round(rect.top)).toBeGreaterThanOrEqual(0);
      await expect(Math.round(rect.bottom)).toBeLessThanOrEqual(
        window.innerHeight,
      );
    }
  },
};

export const DeclinesAfterRefusal: Story = {
  ...story(
    "Decline after a refused Launch notes approval",
    false,
    "waiting",
    "create",
  ),
  name: "Decline after a refused Launch notes approval",
  args: RefusesStaleCreation.args,
  play: async (context) => {
    const { canvas, canvasElement, userEvent } = context;
    await userEvent.click(
      canvas.getByRole("button", { name: "Refresh the personal namespace" }),
    );
    const approve = await checkApprove(
      canvas,
      "Approve",
      "Create Launch notes",
    );
    await userEvent.click(approve);
    await checkRefusal(canvas, approve);
    await userEvent.click(canvas.getByRole("button", { name: "Decline…" }));
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "Decline request" }),
    );
    const outcome = /Declined by Elena Ortiz · Nothing created · Harbor told/;
    await expect(await findReceiptMatching(canvas, outcome)).toBeVisible();
    await expect(canvas.queryByRole("alert")).not.toBeInTheDocument();
    await followInbox(context, "/inbox?namespace=elena");
    await expect(await findReceiptMatching(canvas, outcome)).toBeVisible();
  },
};

export const DeclinesFromCodingTool: Story = {
  name: "Decline from a coding tool",
  play: async (context) => {
    const { canvas, canvasElement, userEvent } = context;
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(canvas.getByRole("button", { name: "Decline…" }));
    await userEvent.type(
      await page.findByRole("textbox"),
      "Share this after review.",
    );
    await userEvent.click(
      page.getByRole("button", { name: "Decline request" }),
    );
    await expect(
      await findReceiptMatching(
        canvas,
        /Declined by Elena Ortiz.*Nothing sent.*Harbor told/,
      ),
    ).toBeVisible();
    await followInbox(context, "/inbox?namespace=rowanfield");
    await expect(await canvas.findByText(/R-60/)).toBeVisible();
    await expect(
      receiptMatching(
        canvas,
        /Declined by Elena Ortiz.*Nothing sent.*Harbor told/,
      ),
    ).toBeVisible();
  },
};

function ScopedCodingTool() {
  const [routes, setRoutes] = useState<readonly RouteId[]>([
    "step_up_link",
    "namespace",
    "inbox",
  ]);
  return (
    <FrameWebBase.Provider value="/rowanfield">
      <SampleRouteScope.Provider value={{ restrictedTo: routes }}>
        <Button
          onClick={() => {
            setRoutes(["step_up_link", "namespace", "inbox", "home"]);
          }}
        >
          Allow Home
        </Button>
        <Button
          onClick={() => {
            setRoutes(["step_up_link", "namespace", "home"]);
          }}
        >
          Withhold Inbox
        </Button>
        <OwnAgentStepUpStory kind="one" state="waiting" />
      </SampleRouteScope.Provider>
    </FrameWebBase.Provider>
  );
}

export const ScopedReturn: Story = {
  name: "Keep coding-tool return scope when routes change",
  render: () => <ScopedCodingTool />,
  play: async (context) => {
    const { canvas, userEvent } = context;
    const inbox = canvas.getByRole("link", { name: "Back to Inbox" });
    await expect(inbox).toHaveAttribute(
      "href",
      "/rowanfield/inbox?namespace=rowanfield",
    );
    let intercepted = true;
    const document = inbox.ownerDocument;
    document.addEventListener(
      "click",
      (event) => {
        intercepted = event.defaultPrevented;
        event.preventDefault();
      },
      { once: true },
    );
    inbox.dispatchEvent(
      new MouseEvent("click", {
        bubbles: true,
        cancelable: true,
        ctrlKey: true,
      }),
    );
    await expect(intercepted).toBe(false);
    await expect(
      canvas.getByRole("heading", { name: "Share the Crew FAQ" }),
    ).toBeVisible();
    await followInbox(context, "/rowanfield/inbox?namespace=rowanfield");
    await userEvent.click(canvas.getByRole("button", { name: "Allow Home" }));
    await expect(
      canvas.queryByRole("link", { name: "Home" }),
    ).not.toBeInTheDocument();
    await userEvent.click(
      canvas.getByRole("button", { name: "Withhold Inbox" }),
    );
    await expect(
      await canvas.findByRole("heading", { name: "Share the Crew FAQ" }),
    ).toBeVisible();
    await expect(
      canvas.queryByRole("link", { name: "Back to Inbox" }),
    ).not.toBeInTheDocument();
  },
};

function ChangedApprovalKind() {
  const [kind, setKind] = useState<OwnAgentCase>("one");
  return (
    <>
      <Button
        onClick={() => {
          setKind("create");
        }}
      >
        Switch to a space creation request
      </Button>
      <Button
        onClick={() => {
          setKind("one");
        }}
      >
        Return to the sharing request
      </Button>
      <OwnAgentStepUpStory kind={kind} state="waiting" />
    </>
  );
}

export const RefusesMismatchedDecision: Story = {
  name: "Refuse a mismatched product request",
  render: () => <ChangedApprovalKind />,
  play: async (context) => {
    const { canvas, userEvent } = context;
    await userEvent.click(
      canvas.getByRole("button", {
        name: "Switch to a space creation request",
      }),
    );
    await userEvent.click(
      await checkApprove(canvas, "Approve", "Share the Crew FAQ"),
    );
    await expect(await canvas.findByRole("alert")).toHaveTextContent(
      "This request changed. It is still open.",
    );
    await expect(canvas.getByText(/R-60/)).toBeVisible();
    await expect(
      canvas.getByRole("heading", { name: "Share the Crew FAQ" }),
    ).toBeVisible();
    await expect(
      canvas.getByRole("link", { name: "Back to Inbox" }),
    ).toHaveAttribute("href", "/inbox?namespace=rowanfield");
    await expect(
      canvas.queryByText(/Launch notes created/),
    ).not.toBeInTheDocument();
    await expect(
      canvas.queryByText(/Launch material shared/),
    ).not.toBeInTheDocument();
    await userEvent.click(
      canvas.getByRole("button", { name: "Return to the sharing request" }),
    );
    await userEvent.click(
      await checkApprove(canvas, "Approve", "Share the Crew FAQ"),
    );
    await expect(
      await canvas.findByText(/Launch material shared/),
    ).toBeVisible();
    await expect(canvas.queryByRole("alert")).not.toBeInTheDocument();
    await followInbox(context, "/inbox?namespace=rowanfield");
    await expect(canvas.getByText(/R-60/)).toBeVisible();
    await expect(
      receiptMatching(
        canvas,
        /Launch material shared.*Elena Ortiz.*on the step-up page/,
      ),
    ).toBeVisible();
  },
};

export const CreationDeclined: Story = {
  ...story("Space creation declined", false, "declined", "create"),
  name: "Space creation declined",
};

export const CreationDeclinedPhone: Story = {
  ...story("Space creation declined on a phone", true, "declined", "create"),
  name: "Space creation declined on a phone",
};

export const CreationWithdrawn: Story = {
  ...story("Space creation withdrawn", false, "withdrawn", "create"),
  name: "Space creation withdrawn",
};

export const CreationWithdrawnPhone: Story = {
  ...story("Space creation withdrawn on a phone", true, "withdrawn", "create"),
  name: "Space creation withdrawn on a phone",
};

export const CreationAlreadyDecided: Story = {
  ...story("Space creation already decided", false, "decided", "create"),
  name: "Space creation already decided",
};

export const CreationAlreadyDecidedPhone: Story = {
  ...story(
    "Space creation already decided on a phone",
    true,
    "decided",
    "create",
  ),
  name: "Space creation already decided on a phone",
};
