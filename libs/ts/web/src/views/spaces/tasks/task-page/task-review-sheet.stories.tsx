import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { Button } from "@lorebay/ui/button";
import { expect, within } from "storybook/test";
import { HomeTaskReview } from "../../../../sample/home-task-review";
import { SpaceStoryDestination } from "../../../../sample/space-story-route";
import { useSpaceStorySession } from "../../../../sample/story-session";

function CurrentReview({ phone = false }: { phone?: boolean }) {
  const session = useSpaceStorySession();
  const [open, setOpen] = useState(true);
  const [destination, setDestination] = useState<string>();
  const [receipt, setReceipt] = useState<string>();
  return destination ? (
    <SpaceStoryDestination
      href={destination}
      phone={phone}
      session={session}
      navigate={setDestination}
      onBack={() => {
        setDestination(undefined);
      }}
    />
  ) : open ? (
    <HomeTaskReview
      phone={phone}
      onClose={() => {
        setOpen(false);
      }}
      onNavigate={setDestination}
      onVerdict={(verdict, version) => {
        setReceipt(`Version ${String(version)} · ${verdict}`);
      }}
    />
  ) : (
    <>
      {receipt && <output>{receipt}</output>}
      <Button
        onClick={() => {
          setOpen(true);
        }}
      >
        Open review
      </Button>
    </>
  );
}

const meta = {
  title: "Spaces/Tasks/Task page/Review sheet",
  component: CurrentReview,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof CurrentReview>;
export default meta;
type Story = StoryObj<typeof meta>;

export const ReviewSheet: Story = {
  name: "Current result review sheet",
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const review = within(
      await page.findByRole("dialog", { name: "Review result" }),
    );
    await expect(
      await review.findByRole("heading", { name: "Crew FAQ and emails" }),
    ).toBeVisible();
  },
};

export const ReviewSheetPhone: Story = {
  name: "Current result review sheet on a phone",
  args: { phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
