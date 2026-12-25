import type { Meta, StoryObj } from "@storybook/react-vite";
import { ListChecks } from "lucide-react";
import { useRef, useState } from "react";
import { waitFor, within } from "storybook/test";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { agent, person, world } from "../../story-data/world";
import { judgmentRow, targetRow } from "../check-row/check-row.examples";
import { FindingForm, type FindingFormProps } from "./finding-form";
import styles from "./finding-form-stories.module.css";

const meta = {
  title: "Product/Goals/FindingForm",
  component: FindingForm,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof FindingForm>;

export default meta;
type Story = StoryObj;
type Surface = NonNullable<FindingFormProps["variant"]>;
type Frame =
  | "empty"
  | "pass"
  | "fail"
  | "saving"
  | "saved"
  | "changed"
  | "retry"
  | "revision"
  | "replacement"
  | "long";

const pricing = world.goals.find(({ name }) => name === "Crew pricing page");
const coupon = pricing?.checks.find(({ key }) => key === "C-2");
const author = agent("quill");
const reviewer = person("elena");
if (!pricing || !coupon || !author || !reviewer) {
  throw new Error(
    "The finding form needs its goal, check, author and reviewer to show a decision.",
  );
}
const goal = pricing.name;
const receipt = {
  reviewer: reviewer.name.split(" ")[0] ?? reviewer.name,
  reviewerName: reviewer.name,
  date: "Nov 21",
};
const originalCheck = {
  id: "pricing-coupon-retirement",
  checkKey: coupon.key,
  wording: coupon.text,
  revision: "version 2",
  state: "says",
  status: "Quill says it passes",
  metadata: "Quill · Nov 20",
  proof: coupon.proof,
  finding: {
    kind: "agent",
    agent: { name: author.name, tone: "tint-2" },
    text: "Retired 14 old coupons; the coupon export lists none still active.",
    label: "says it passes",
  },
} satisfies FindingFormProps["check"];
const changedCheck = {
  ...originalCheck,
  wording: "Old coupons retired or merged",
  revision: "version 3",
  state: "cleared",
  status: "Cleared",
  metadata: "Quill's pass cleared when the wording changed",
} satisfies FindingFormProps["check"];
const change = {
  previous: originalCheck.wording,
  author: "Quill",
  against: "version 2",
  rationale: "Two coupons belong to the merged rule, so they stay.",
};
const latest = {
  label: "Latest: Quill says it passes · Nov 20",
  evidence: { label: "evidence" },
};
const passNote = "The coupon export shows no old coupons left.";
const failNote = "Two old coupons are still active.";
const longLocation =
  "https://müller-gmbh.example.com/contracts/crew/discount-policy/international-partner-renewals/current-coupon-export";

function Example({ variant, frame }: { variant: Surface; frame: Frame }) {
  const [open, setOpen] = useState(true);
  const [changed, setChanged] = useState(frame === "changed");
  const [replaced, setReplaced] = useState(false);
  const saves = useRef(0);
  const check = replaced
    ? { ...originalCheck, id: "partner-coupon-retirement" }
    : changed
      ? changedCheck
      : originalCheck;
  const form = (
    <Card className={styles.card}>
      <FindingForm
        variant={variant}
        goal={
          frame === "long"
            ? "Crew pricing page for Müller GmbH and its international renewal partners"
            : goal
        }
        check={
          frame === "long"
            ? {
                ...check,
                wording:
                  "Old coupons retired or merged into the current partner renewal rule",
                proof: longLocation,
                metadata:
                  "Quill · Pricing and international partner renewals · Nov 20",
              }
            : check
        }
        open={open}
        onOpenChange={setOpen}
        requestContext="Opened from Quill's request to review this goal"
        latest={latest}
        wordingChange={changed ? change : undefined}
        defaultDraft={
          frame === "changed"
            ? { evidence: passNote }
            : frame === "fail"
              ? { result: "fail", evidence: failNote }
              : frame === "long"
                ? { evidence: longLocation }
                : frame === "empty" || replaced
                  ? undefined
                  : { result: "pass", evidence: passNote }
        }
        onSave={async (finding, { signal }) => {
          if (
            finding.checkId !== check.id ||
            finding.revision !== check.revision
          ) {
            throw new Error(
              "Finding does not match the current check and wording",
            );
          }
          saves.current += 1;
          if (frame === "saving" && saves.current === 1) {
            await new Promise<void>((resolve) => {
              signal.addEventListener(
                "abort",
                () => {
                  resolve();
                },
                { once: true },
              );
            });
          } else {
            await new Promise<void>((resolve) => {
              setTimeout(resolve, 600);
            });
          }
          if (frame === "retry" && saves.current === 1)
            throw new Error("Save failed");
          return receipt;
        }}
      />
    </Card>
  );

  if (variant === "phone") {
    return (
      <PhoneStoryShell tab="Spaces" push={{ back: "Goals", title: goal }}>
        <Tray className={styles.tray}>
          <TrayHeader icon={ListChecks} heading="Checks" />
          {form}
        </Tray>
      </PhoneStoryShell>
    );
  }

  return (
    <main className={styles.stage} data-variant={variant}>
      <VisuallyHidden render={<h1 />}>{goal}</VisuallyHidden>
      {form}
      {frame === "replacement" && (
        <Button
          className={styles.change}
          onClick={() => {
            setReplaced(true);
          }}
        >
          Show another check
        </Button>
      )}
      {frame === "revision" && (
        <Button
          className={styles.change}
          onClick={() => {
            setChanged(true);
          }}
        >
          Update wording
        </Button>
      )}
    </main>
  );
}

function frameStory(variant: Surface, frame: Frame): Story {
  const story: Story = {
    render: () => (
      <Example key={`${variant}-${frame}`} variant={variant} frame={frame} />
    ),
    ...(variant === "phone"
      ? { globals: { viewport: { value: "phone", isRotated: false } } }
      : {}),
  };
  if (frame === "saving" || frame === "saved") {
    story.play = async ({ canvasElement, userEvent }) => {
      const canvas = within(canvasElement.ownerDocument.body);
      await userEvent.click(
        await canvas.findByRole("button", { name: "Save check" }),
      );
      await waitFor(() => {
        if (frame === "saved")
          canvas.getByRole("button", { name: "Check again" });
        else canvas.getByRole("button", { name: "Saving" });
      });
    };
  }
  return story;
}

export const Inline = frameStory("inline", "empty");
export const InlinePass = frameStory("inline", "pass");
export const InlineFail = frameStory("inline", "fail");
export const InlineSaving = frameStory("inline", "saving");
export const InlineSaved = frameStory("inline", "saved");
export const InlineWordingChanged = frameStory("inline", "changed");

export const Dialog = frameStory("dialog", "empty");
export const DialogPass = frameStory("dialog", "pass");
export const DialogFail = frameStory("dialog", "fail");
export const DialogSaving = frameStory("dialog", "saving");
export const DialogSaved = frameStory("dialog", "saved");
export const DialogWordingChanged = frameStory("dialog", "changed");

export const PhoneSheet = frameStory("phone", "empty");
export const PhoneSheetPass = frameStory("phone", "pass");
export const PhoneSheetFail = frameStory("phone", "fail");
export const PhoneSheetSaving = frameStory("phone", "saving");
export const PhoneSheetSaved = frameStory("phone", "saved");
export const PhoneSheetWordingChanged = frameStory("phone", "changed");

export const Retry = frameStory("dialog", "retry");
export const RevisionDuringSave = frameStory("inline", "revision");
export const WorstCase = frameStory("phone", "long");
export const ReplaceCheckDuringSave = frameStory("inline", "replacement");

type KindFrame =
  | "reading"
  | "no-value"
  | "other-unit"
  | "reading-saved"
  | "evidence"
  | "evidence-saved"
  | "decided";

const decider = person("dana");
if (!decider)
  throw new Error(
    "The judgment example needs the person who decides the check.",
  );

const targetCheck = {
  ...targetRow,
  id: "pricing-page-load",
  revision: "version 2",
} satisfies FindingFormProps["check"];
const judgmentCheck = {
  ...judgmentRow,
  id: "pricing-page-copy",
  revision: "version 1",
} satisfies FindingFormProps["check"];

function KindExample({
  variant,
  frame,
}: {
  variant: Surface;
  frame: KindFrame;
}) {
  const [open, setOpen] = useState(true);
  const reading =
    frame === "reading" ||
    frame === "no-value" ||
    frame === "other-unit" ||
    frame === "reading-saved";
  const decides = frame === "decided";
  const saver = decides ? decider : reviewer;
  const form = (
    <Card className={styles.card}>
      <FindingForm
        variant={variant}
        goal={goal}
        check={reading ? targetCheck : judgmentCheck}
        decides={decides}
        open={open}
        onOpenChange={setOpen}
        defaultDraft={
          frame === "reading"
            ? { evidence: "" }
            : frame === "no-value"
              ? { evidence: "page-load-trace.json" }
              : frame === "other-unit"
                ? { value: "0.118 s", evidence: "page-load-trace.json" }
                : frame === "reading-saved"
                  ? {
                      value: "112",
                      evidence: "Median of ten loads after the cache fix.",
                    }
                  : {
                      result: "pass",
                      evidence: "Read the draft against the new rules.",
                    }
        }
        onSave={async () => {
          await new Promise<void>((resolve) => {
            setTimeout(resolve, 600);
          });
          return {
            reviewer: saver?.name.split(" ")[0] ?? "Elena",
            reviewerName: saver?.name ?? "Elena Ortiz",
            date: "Nov 21",
            at: "2026-11-21T12:00:00Z",
          };
        }}
      />
    </Card>
  );

  if (variant === "phone") {
    return (
      <PhoneStoryShell tab="Spaces" push={{ back: "Goals", title: goal }}>
        <Tray className={styles.tray}>
          <TrayHeader icon={ListChecks} heading="Checks" />
          {form}
        </Tray>
      </PhoneStoryShell>
    );
  }

  return (
    <main className={styles.stage} data-variant={variant}>
      <VisuallyHidden render={<h1 />}>{goal}</VisuallyHidden>
      {form}
    </main>
  );
}

function kindStory(variant: Surface, frame: KindFrame): Story {
  const story: Story = {
    render: () => (
      <KindExample
        key={`${variant}-${frame}`}
        variant={variant}
        frame={frame}
      />
    ),
    ...(variant === "phone"
      ? { globals: { viewport: { value: "phone", isRotated: false } } }
      : {}),
  };
  if (
    frame === "reading-saved" ||
    frame === "evidence-saved" ||
    frame === "decided"
  ) {
    story.play = async ({ canvasElement, userEvent }) => {
      const canvas = within(canvasElement.ownerDocument.body);
      await userEvent.click(
        await canvas.findByRole("button", { name: "Save check" }),
      );
      await waitFor(() => {
        canvas.getByRole("button", { name: "Check again" });
      });
    };
  }
  if (frame === "no-value") {
    story.play = async ({ canvasElement, userEvent }) => {
      const canvas = within(canvasElement.ownerDocument.body);
      await userEvent.click(
        await canvas.findByRole("button", { name: "Save check" }),
      );
      const expected = `Not recorded: a reading on ${targetCheck.checkKey} needs a value in ms.`;
      await canvas.findAllByText(
        (_, element) =>
          element?.tagName === "SPAN" && element.textContent === expected,
      );
    };
  }
  return story;
}

export const TargetReading = kindStory("inline", "reading");
export const TargetReadingWithoutValue = kindStory("inline", "no-value");
export const TargetReadingInAnotherUnit = kindStory("inline", "other-unit");
export const TargetReadingSaved = kindStory("inline", "reading-saved");
export const TargetReadingOnPhone = kindStory("phone", "reading");
export const JudgmentEvidence = kindStory("inline", "evidence");
export const JudgmentEvidenceSaved = kindStory("inline", "evidence-saved");
export const JudgmentDecided = kindStory("inline", "decided");
export const JudgmentEvidenceOnPhone = kindStory("phone", "evidence");
