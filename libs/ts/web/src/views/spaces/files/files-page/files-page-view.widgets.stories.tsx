import { SlotPlaceholder } from "@lorebay/ui/slot-placeholder";
import { world } from "@lorebay/ui/story-data";
import { useState } from "react";
import { expect, within } from "storybook/test";
import { routePath } from "../../../../routes";
import { sampleRouteAddress } from "../../../../sample/sample-destination";
import { requiredFixture } from "../../../../sample/required-fixture";
import { fileOrderingResults as fullResults } from "../../../../sample/space-file-results";
import { LatestResults } from "@lorebay/ui/latest-results";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { PinnedSpaceFilesStory } from "../../../../sample/space-files-story";
const meta = {
  title: "Spaces/Files/Widgets",
  component: PinnedSpaceFilesStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof PinnedSpaceFilesStory>;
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
export const NearLimit: Story = {
  ...story("near-limit"),
  name: "Near the limit",
};
export const NearLimitPhone: Story = {
  ...story("near-limit", true),
  name: "Near the limit on a phone",
};
export const NearLimitAdmin: Story = {
  ...story("near-limit-admin"),
  name: "Near the limit · Admin",
};
export const NearLimitAdminPhone: Story = {
  ...story("near-limit-admin", true),
  name: "Near the limit · Admin on a phone",
};
export const StorageStop: Story = {
  ...story("storage-stop"),
  name: "Storage limit",
};
export const StorageStopPhone: Story = {
  ...story("storage-stop", true),
  name: "Storage limit on a phone",
};
export const StoragePast: Story = {
  ...story("storage-past"),
  name: "Storage past the limit",
};
export const StoragePastPhone: Story = {
  ...story("storage-past", true),
  name: "Storage past the limit on a phone",
};
export const StorageNoLimit: Story = {
  ...story("storage-no-limit"),
  name: "Storage with no limit",
};
export const StorageNoLimitPhone: Story = {
  ...story("storage-no-limit", true),
  name: "Storage with no limit on a phone",
};
export const ResultsFailed: Story = {
  ...story("results-failed"),
  name: "Latest results didn't load",
};
export const ResultsFailedPhone: Story = {
  ...story("results-failed", true),
  name: "Latest results didn't load on a phone",
};
export const StorageTrend: Story = {
  ...story("storage-trend"),
  name: "Storage over 12 weeks",
};
export const Trim: Story = {
  ...story("trim"),
  name: "Versions eligible for trimming",
};
export const TrimPhone: Story = {
  ...story("trim", true),
  name: "Trim older versions on a phone",
};
export const Trimmed: Story = {
  ...story("trimmed"),
  name: "Older versions trimmed",
};
export const TrimmedPhone: Story = {
  ...story("trimmed", true),
  name: "Older versions trimmed on a phone",
};
export const EvidenceForChecks: Story = {
  ...story("default"),
  name: "Evidence for checks",
};
export const StorageNearTheLimit: Story = {
  args: {
    ...story("near-limit").args,
    storageFooter: <SlotPlaceholder name="storageFooter" layout="block" />,
  },
  name: "Storage near the limit",
};
export const TrimOlderVersions: Story = {
  ...story("trim"),
  name: "Trim older versions",
};
export const EveryCheckHasEvidence: Story = {
  ...story("evidence-covered"),
  name: "Every check covered",
};
export const EveryCheckHasEvidencePhone: Story = {
  ...story("evidence-covered", true),
  name: "Every check covered on a phone",
};
export const NoFilesWithChecks: Story = {
  ...story("no-files-with-checks"),
  name: "No files, with checks",
};
export const NoFilesWithChecksPhone: Story = {
  ...story("no-files-with-checks", true),
  name: "No files, with checks on a phone",
};
export const EvidenceForChecksPhone: Story = {
  ...story("default", true),
  name: "Evidence for checks on a phone",
};

export const FurtherWidgets: Story = {
  ...story("further"),
  name: "Further widgets",
};
export const FurtherWidgetsPhone: Story = {
  ...story("further", true),
  name: "Further widgets on a phone",
};
export const FurtherWidgetsEmpty: Story = {
  ...story("further-empty"),
  name: "Further widgets, empty",
};
export const FurtherWidgetsEmptyPhone: Story = {
  ...story("further-empty", true),
  name: "Further widgets, empty on a phone",
};

export const StorageNearTheLimitPhone: Story = {
  ...story("near-limit", true),
  name: "Storage near the limit on a phone",
};

export const NoChecks: Story = { ...story("empty-lead"), name: "No checks" };
export const NoChecksPhone: Story = {
  ...story("empty-lead", true),
  name: "No checks on a phone",
};

const widgetLimit = 3;
const overlappingBase = routePath("file", {
  namespace: world.org.slug,
  space: "crew",
  path: "preview",
});
function OrderedResults({ base }: { base: string }) {
  const [opened, setOpened] = useState<string>();
  const results = fullResults.map((item) => ({
    ...item,
    href: base + item.href,
  }));
  return (
    <>
      <LatestResults
        variant="cover-shelf"
        headingLevel={2}
        results={results}
        spaceId="crew"
        limit={widgetLimit}
        today="2026-11-25"
        readerId={world.me.personal}
        size="L"
        onOpenResult={(result) => {
          const route = sampleRouteAddress(base, result.href, {
            restrictedTo: ["file"],
          });
          if (route?.id === "file") setOpened(route.href);
        }}
      />
      {opened && <output aria-label="Opened file">{opened}</output>}
    </>
  );
}

async function orderResults(
  {
    canvas,
    canvasElement,
    userEvent,
  }: Parameters<NonNullable<Story["play"]>>[0],
  base: string,
) {
  const preferred = requiredFixture(
    fullResults.at(-1),
    "result awaiting the reader",
  );
  const name = new RegExp(preferred.title);
  await expect(canvas.queryByRole("link", { name })).not.toBeInTheDocument();
  await expect(canvas.getByLabelText("Nov 20: 1")).toBeInTheDocument();
  await userEvent.click(
    canvas.getByRole("button", { name: "Latest results options" }),
  );
  const page = within(canvasElement.ownerDocument.body);
  await userEvent.click(
    await page.findByRole("menuitemradio", { name: "For me first" }),
  );
  const link = await canvas.findByRole("link", { name });
  await expect(link).toHaveAttribute("href", base + preferred.href);
  await expect(canvas.getAllByRole("link")).toHaveLength(widgetLimit);
  await expect(canvas.getByLabelText("Nov 20: 1")).toBeInTheDocument();
  let handled = true;
  link.ownerDocument.addEventListener(
    "click",
    (event) => {
      handled = event.defaultPrevented;
      event.preventDefault();
    },
    { once: true },
  );
  link.dispatchEvent(
    new MouseEvent("click", { bubbles: true, cancelable: true, ctrlKey: true }),
  );
  await expect(handled).toBe(false);
  await expect(canvas.queryByLabelText("Opened file")).not.toBeInTheDocument();
  await userEvent.click(link);
  await expect(canvas.getByLabelText("Opened file")).toHaveTextContent(
    preferred.href,
  );
}

export const FullOrderBeforeLimit: Story = {
  name: "Order results before applying the shelf limit",
  render: () => <OrderedResults base="" />,
  play: (context) => orderResults(context, ""),
};

export const FullOrderAtOverlappingMount: Story = {
  name: "Order results and open the file from a mounted shelf",
  render: () => <OrderedResults base={overlappingBase} />,
  play: (context) => orderResults(context, overlappingBase),
};
