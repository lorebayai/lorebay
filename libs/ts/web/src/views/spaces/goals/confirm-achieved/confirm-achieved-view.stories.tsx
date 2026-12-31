import { world } from "@lorebay/ui/story-data";
import { useContext, useState } from "react";
import { expect, userEvent, within } from "storybook/test";
import { type GoalConfirmation } from "../../../../api/goal-confirmation";
import { routePath } from "../../../../routes";
import {
  everySurface,
  sampleNavigation,
  sharedFrame,
} from "../../../../sample/frame";
import { goalLiveSample } from "../../../../sample/goal-live";
import { quotedWords } from "../../../../sample/goal-words";
import { requiredFixture } from "../../../../sample/required-fixture";
import {
  intersectSampleRouteScope,
  SampleRouteScope,
} from "../../../../sample/sample-destination";
import { contentWritable } from "../../../../sample/space-access";
import {
  sampleReader,
  storySpaceMembership,
} from "../../../../sample/story-account";
import { useSpaceStorySession } from "../../../../sample/story-session";
import {
  ConfirmAchievedShortLink,
  ConfirmAchievedView,
} from "./confirm-achieved-view";

import type { Meta, StoryObj } from "@storybook/react-vite";
import { GoalStory } from "../../../../sample/goal-story";

const meta = {
  title: "Spaces/Goals/Confirm achieved",
  component: GoalStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof GoalStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const ConfirmSheet: Story = {
  name: "Confirm achieved",
  args: { state: "confirm-sheet" },
};

export const ConfirmSheetPhone: Story = {
  name: "Confirm achieved on a phone",
  args: { state: "confirm-sheet", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ReviewSheet: Story = {
  name: "Review checks & confirm",
  args: { state: "review-sheet" },
};

export const ReviewSheetPhone: Story = {
  name: "Review checks & confirm on a phone",
  args: { state: "review-sheet", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NotYet: Story = {
  name: "Not yet takes a reason",
  args: { state: "not-yet" },
};

export const NotYetPhone: Story = {
  name: "Not yet · reason on a phone",
  args: { state: "not-yet", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

const shortLinkSurfaces = new Set(
  [...everySurface].filter((surface) => surface !== "achievement_requests"),
);

function GoalShortLink({
  review = false,
  phone = false,
  restrictedTo,
}: {
  review?: boolean;
  phone?: boolean;
  restrictedTo?: readonly string[];
}) {
  const parentScope = useContext(SampleRouteScope);
  const scope = intersectSampleRouteScope(parentScope, {
    released: shortLinkSurfaces,
    restrictedTo,
  });
  const session = useSpaceStorySession();
  const reader = sampleReader(sharedFrame.viewer, undefined, "crew");
  const access = reader && storySpaceMembership(session, reader, "crew");
  const goal = goalLiveSample(review ? "claimed-done" : "done");
  const evidence = requiredFixture(goal.confirmation, "Crew launch evidence");
  const revision = requiredFixture(evidence.revision, "Goal revision");
  const [receipt, setReceipt] = useState<string>();
  const [closed, setClosed] = useState(false);
  const key = requiredFixture(goal.key, "Crew launch");
  const preview: GoalConfirmation = {
    revision,
    effects: [evidence.effect],
    spend: [evidence.spend],
    checks: evidence.checks.map((finding) => {
      const row = {
        key: finding.key,
        wording: quotedWords(finding.text, world.me.name),
        state_line: `${finding.by} · ${finding.when}`,
        source: finding.by,
      };
      const entry = {
        label: finding.proof,
        url: finding.href ?? null,
        attached: null,
      };
      return finding.needsOwnerPass
        ? { ...row, state: "claimed_pass", evidence: [entry] }
        : {
            ...row,
            state: "passed",
            evidence: [entry],
            corroboration: finding.claim,
          };
    }),
  };
  if (closed || receipt) return receipt ? <output>{receipt}</output> : null;
  const authorized = access?.role === "Owner" && contentWritable(access);
  return (
    <ConfirmAchievedShortLink
      namespace={world.org.slug}
      spaceId={goal.spaceId}
      spaceSlug={goal.spaceId}
      goalKey={key}
      goalId={goal.id}
      navigation={sampleNavigation(
        { ...sharedFrame, ...scope },
        undefined,
        authorized,
      )}
      subject={{
        kind: "goal",
        spaceId: goal.spaceId,
        goalId: goal.id,
        goalKey: key,
        revision,
      }}
      authority={{ confirm: authorized, notYet: authorized }}
      context={goal.goal}
      agent={goal.agent}
      focusedHref={evidence.href}
      preview={preview}
      review={review}
      phone={phone}
      onClose={() => {
        setClosed(true);
      }}
      onConfirm={({ subject, passes }) => {
        setReceipt(
          `Confirmed ${subject.goalKey} at revision ${String(subject.revision)}${passes.length ? ` · ${passes.join(", ")}` : ""}`,
        );
        return undefined;
      }}
      onNotYet={({ reason }) => {
        setReceipt(reason);
        return undefined;
      }}
    />
  );
}

export const ConfirmFocused: Story = {
  name: "Short link",
  render: () => <GoalShortLink />,
};

export const ReviewFocused: Story = {
  name: "Review checks & confirm from a short link",
  render: () => <GoalShortLink review />,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const confirm = await page.findByRole("button", {
      name: "Confirm",
    });
    await expect(confirm).toBeDisabled();
    await userEvent.click(
      await page.findByRole("checkbox", { name: "Pass this check" }),
    );
    await userEvent.click(confirm);
    await expect(
      await page.findByText("Confirmed G-1 at revision 2 · C-2"),
    ).toBeVisible();
  },
};

export const ConfirmFocusedPhone: Story = {
  name: "Confirm achieved from a short link on a phone",
  render: () => <GoalShortLink phone />,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ReviewFocusedPhone: Story = {
  name: "Review checks & confirm from a short link on a phone",
  render: () => <GoalShortLink review phone />,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const RestrictedShortLink: Story = {
  name: "Short link outside the available routes",
  render: () => <GoalShortLink restrictedTo={["goal"]} />,
  async play({ canvas, canvasElement }) {
    await expect(
      canvas.queryByText("Launch asset checklist · Priya Nair"),
    ).not.toBeInTheDocument();
    await expect(
      canvas.queryByRole("button", { name: "Confirm" }),
    ).not.toBeInTheDocument();
    await expect(
      canvasElement.ownerDocument.querySelector(
        `a[href="${routePath("goal_link", { token: "3vb8yt6c" })}"]`,
      ),
    ).toBeNull();
  },
};

function GoalBackedAfterRelease() {
  const session = useSpaceStorySession();
  const reader = sampleReader(sharedFrame.viewer, undefined, "crew");
  const access = reader && storySpaceMembership(session, reader, "crew");
  const goal = goalLiveSample("done");
  const evidence = requiredFixture(goal.confirmation, "Crew launch evidence");
  const revision = requiredFixture(evidence.revision, "Goal revision");
  const key = requiredFixture(goal.key, "Crew launch");
  const [receipt, setReceipt] = useState<string>();
  const preview: GoalConfirmation = {
    revision,
    effects: [evidence.effect],
    spend: [evidence.spend],
    checks: evidence.checks.map((finding) => ({
      key: finding.key,
      wording: quotedWords(finding.text, world.me.name),
      state: "passed",
      state_line: `${finding.by} · ${finding.when}`,
      source: finding.by,
      evidence: [
        {
          label: finding.proof,
          url: finding.href ?? null,
          attached: null,
        },
      ],
      corroboration: finding.claim,
    })),
  };
  if (receipt) return <output>{receipt}</output>;
  const authorized = access?.role === "Owner" && contentWritable(access);
  return (
    <ConfirmAchievedView
      namespace={world.org.slug}
      spaceId={goal.spaceId}
      spaceSlug={goal.spaceId}
      goalKey={key}
      goalId={goal.id}
      navigation={sampleNavigation(
        { ...sharedFrame, released: everySurface },
        undefined,
        authorized,
      )}
      subject={{
        kind: "goal",
        spaceId: goal.spaceId,
        goalId: goal.id,
        goalKey: key,
        revision,
      }}
      authority={{ confirm: authorized, notYet: authorized }}
      context={goal.goal}
      agent={goal.agent}
      preview={preview}
      phone={false}
      onClose={() => undefined}
      onConfirm={({ subject }) => {
        setReceipt(
          `Confirmed ${subject.goalKey} at revision ${String(subject.revision)}`,
        );
        return undefined;
      }}
      onNotYet={() => undefined}
    />
  );
}

export const GoalBackedWithRequestsReleased: Story = {
  name: "Goal-backed confirmation after requests release",
  render: () => <GoalBackedAfterRelease />,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const confirm = await page.findByRole("button", { name: "Confirm" });
    await expect(confirm).toBeEnabled();
    await userEvent.click(confirm);
    await expect(
      await page.findByText("Confirmed G-1 at revision 1"),
    ).toBeVisible();
  },
};
