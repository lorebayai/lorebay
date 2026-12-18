import type { KindActor } from "@lorebay/ui/kind-mark";
import type { ProvenanceSegment } from "@lorebay/ui/provenance-line";
import { world } from "@lorebay/ui/story-data";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { expect, userEvent, within } from "storybook/test";
import { routePath } from "../../../../routes";
import { sampleNavigation, sharedFrame } from "../../../../sample/frame";
import type { DecisionDetails, HeldPick, Outcome, Request } from "../request";
import {
  FocusedRequestView,
  type FocusedRequestViewProps,
} from "./focused-request-view";

const marketingSpace = {
  href: routePath("space", {
    namespace: world.org.slug,
    space: "marketing",
  }),
  label: "Marketing",
};

const quillActor: KindActor = {
  name: "Quill",
  type: "agent",
  tint: 1,
};

const quillProvenance: readonly ProvenanceSegment[] = [
  { kind: "agent", name: "Quill", forName: world.me.name },
];

const standaloneQuestion: Request = {
  id: "R-12",
  targetRequestId: "R-12",
  kind: "Question",
  asker: "Quill",
  askerSponsor: world.me.name,
  age: "2 min",
  minutes: 2,
  blocking: false,
  target: {
    spaceId: "marketing",
    section: "tasks",
    title: "Marketing",
    href: marketingSpace.href,
  },
  question: "Should Quill archive October campaign banners after launch?",
  options: [
    { id: "opt-archive", label: "Archive October drafts", recommended: true },
    { id: "opt-keep", label: "Keep both folders active" },
  ],
  why: "The campaign folder hits 40 older variants once Friday's assets publish.",
  meanwhile: "Preparing the final asset index.",
};

const taskApproval: Request = {
  id: "R-14",
  targetRequestId: "R-14",
  kind: "Approval",
  asker: "Quill",
  askerSponsor: world.me.name,
  age: "4 min",
  minutes: 4,
  blocking: true,
  target: {
    spaceId: "marketing",
    section: "tasks",
    objectKey: "T-18",
    title: "Publish updated product release notes to site",
    href: routePath("task", {
      namespace: world.org.slug,
      space: "marketing",
      key: "T-18",
    }),
  },
  question: "Publish updated product release notes to site",
  approval: {
    values: [
      { name: "Environment", value: "Production web" },
      { name: "Window", value: "Tue 09:00 UTC" },
    ],
  },
  meanwhile: "Waiting on approval before deploy.",
};

const spacelessQuestion: Request = {
  ...standaloneQuestion,
  id: "019ba8d1-c480-7e21-9a4b-6c0d8e2f1a35",
  targetRequestId: undefined,
  question: "Keep Friday morning launch digests at 09:00 UTC?",
  options: [
    { id: "opt-friday", label: "Keep Friday 09:00 UTC", recommended: true },
    { id: "opt-monday", label: "Move to Monday 09:00 UTC" },
  ],
  why: "Digest delivery summarizes launches across your workspace every Friday.",
  target: {
    spaceId: "",
    section: "tasks",
    title: "Direct request",
  },
};

function InteractiveFocusedRequest({
  initialOutcome,
  initialHeld,
  allowedVerbs = ["Answered", "Approved", "Declined"],
  ...props
}: Omit<
  FocusedRequestViewProps,
  "onDecision" | "isDecisionAllowed" | "navigation"
> & {
  initialOutcome?: Outcome;
  initialHeld?: HeldPick;
  allowedVerbs?: readonly string[];
}) {
  const [outcome, setOutcome] = useState<Outcome | undefined>(initialOutcome);
  const [held, setHeld] = useState<HeldPick | undefined>(initialHeld);

  return (
    <FocusedRequestView
      {...props}
      navigation={sampleNavigation(sharedFrame)}
      outcome={outcome}
      held={held}
      onUndo={
        held
          ? () => {
              setHeld(undefined);
              setOutcome(undefined);
            }
          : undefined
      }
      isDecisionAllowed={(verb) =>
        !outcome && !held && allowedVerbs.includes(verb)
      }
      onDecision={(
        verb: string,
        answer: string,
        _pointer?: boolean,
        details?: DecisionDetails,
      ) => {
        if (verb === "Answered" && details?.pickedOptionId) {
          setHeld({ until: Date.now() + 10_000 });
          setOutcome({ verb: "Answered", answer });
          return;
        }
        setOutcome({
          verb,
          answer,
          message: details?.reason,
        });
      }}
    />
  );
}

const meta = {
  title: "Spaces/Requests/Waiting on you/Focused request",
  component: InteractiveFocusedRequest,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof InteractiveFocusedRequest>;

export default meta;
type Story = StoryObj<typeof meta>;

export const QuestionPage: Story = {
  name: "Standalone request page · pending Question",
  args: {
    variant: "page",
    phone: false,
    request: standaloneQuestion,
    actor: quillActor,
    space: marketingSpace,
    provenance: quillProvenance,
    back: { href: marketingSpace.href, label: "Back to Marketing" },
    allowedVerbs: ["Answered"],
  },
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(
      await canvas.findByRole("button", { name: /Archive October drafts/i }),
    );
    await expect(
      await canvas.findByRole("button", { name: "Undo" }),
    ).toBeVisible();
    await userEvent.click(canvas.getByRole("button", { name: "Undo" }));
    await expect(
      await canvas.findByRole("button", { name: /Archive October drafts/i }),
    ).toBeEnabled();
  },
};

export const QuestionPagePhone: Story = {
  name: "Phone · standalone Question page",
  args: {
    variant: "page",
    phone: true,
    request: standaloneQuestion,
    actor: quillActor,
    space: marketingSpace,
    provenance: quillProvenance,
    back: { href: marketingSpace.href, label: "Back to Marketing" },
    allowedVerbs: ["Answered"],
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ApprovalPage: Story = {
  name: "Standalone request page · Approval",
  args: {
    variant: "page",
    phone: false,
    request: taskApproval,
    actor: quillActor,
    space: marketingSpace,
    provenance: quillProvenance,
    back: { href: marketingSpace.href, label: "Back to Marketing" },
    allowedVerbs: ["Approved", "Declined"],
  },
};

export const ReadOnlyPage: Story = {
  name: "Standalone request page · viewer without decision access",
  args: {
    variant: "page",
    phone: false,
    request: taskApproval,
    actor: quillActor,
    space: marketingSpace,
    provenance: quillProvenance,
    back: { href: marketingSpace.href, label: "Back to Marketing" },
    allowedVerbs: [],
  },
};

export const ResolvedPage: Story = {
  name: "Standalone request page · settled receipt",
  args: {
    variant: "page",
    phone: false,
    request: standaloneQuestion,
    actor: quillActor,
    space: marketingSpace,
    provenance: quillProvenance,
    initialOutcome: { verb: "Answered", answer: "Archive October drafts" },
    receipt: {
      words: `${world.me.name} answered “Archive October drafts”`,
      detail: `${world.me.name} · on the web`,
      when: "09:14",
    },
    allowedVerbs: [],
  },
};

export const WithdrawnPage: Story = {
  name: "Standalone request page · withdrawn",
  args: {
    variant: "page",
    phone: false,
    request: standaloneQuestion,
    actor: quillActor,
    space: marketingSpace,
    provenance: quillProvenance,
    notice: {
      words: "Request withdrawn",
      detail: "Quill withdrew this request.",
      when: "09:20",
    },
    allowedVerbs: [],
  },
};

export const TaskDrawer: Story = {
  name: "Request drawer · pending Question",
  args: {
    variant: "drawer",
    phone: false,
    request: standaloneQuestion,
    actor: quillActor,
    space: marketingSpace,
    provenance: quillProvenance,
    allowedVerbs: ["Answered"],
  },
  play: async ({ canvasElement }) => {
    const body = within(canvasElement.ownerDocument.body);
    await expect(await body.findByRole("dialog")).toBeVisible();
    await userEvent.click(
      await body.findByRole("button", { name: /Keep both folders active/i }),
    );
    await expect(
      await body.findByRole("button", { name: "Undo" }),
    ).toBeVisible();
  },
};

export const TaskDrawerHeld: Story = {
  name: "Request drawer · held pick with Undo",
  args: {
    variant: "drawer",
    phone: false,
    request: standaloneQuestion,
    actor: quillActor,
    space: marketingSpace,
    provenance: quillProvenance,
    initialOutcome: { verb: "Answered", answer: "Archive October drafts" },
    initialHeld: { until: Date.now() + 9000 },
    allowedVerbs: ["Answered"],
  },
};

export const TaskDrawerPhone: Story = {
  name: "Phone · request drawer",
  args: {
    variant: "drawer",
    phone: true,
    request: standaloneQuestion,
    actor: quillActor,
    space: marketingSpace,
    provenance: quillProvenance,
    allowedVerbs: ["Answered"],
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SpacelessDrawer: Story = {
  name: "Namespace drawer · spaceless request",
  args: {
    variant: "drawer",
    phone: false,
    request: spacelessQuestion,
    actor: quillActor,
    provenance: quillProvenance,
    allowedVerbs: ["Answered"],
  },
};
