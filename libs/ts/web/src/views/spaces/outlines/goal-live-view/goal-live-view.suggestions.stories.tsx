import { expect, userEvent, waitFor, within } from "storybook/test";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { GoalLiveStory } from "../../../../sample/goal-live-story";

const meta = {
  title: "Spaces/Tasks/Suggestions/Goal live view",
  component: GoalLiveStory,
  parameters: { layout: "fullscreen" },
  args: { state: "after" },
} satisfies Meta<typeof GoalLiveStory>;
export default meta;
type Story = StoryObj<typeof meta>;
function addressedRoundTrip(phone = false): Story {
  return {
    args: { state: "addressed", phone },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
    async play({ canvasElement }) {
      const page = within(canvasElement.ownerDocument.body);
      const result = { name: "Plan changed: +2 planned tasks" };
      async function checkReceipt() {
        const link = await page.findByRole("link", result);
        const panel = link.closest<HTMLElement>('article, [role="dialog"]');
        if (!panel) throw new Error("The result belongs to the open record");
        const record = within(panel);
        await expect(
          record.getByText("Elena Ortiz", { exact: true }),
        ).toBeVisible();
        await expect(
          record.getByText("\u2068Check plan limits again\u2069 · Revision 3", {
            exact: true,
          }),
        ).toBeVisible();
        const trail = record.getByRole("list", { name: "Suggestion receipts" });
        await expect(
          within(trail).getByText(
            "Understood as “I’ll verify the live Plans page against our signed sheet before the send.”",
          ),
        ).toBeVisible();
        await expect(
          [...trail.querySelectorAll("time")].map((time) => [
            time.dateTime,
            time.textContent,
          ]),
        ).toEqual([
          ["2026-11-25T10:00:00", "Nov 25, 10:00 AM"],
          ["2026-11-25T10:02:00", "10:02 AM"],
          ["2026-11-25T10:03:00", "10:03 AM"],
          ["2026-11-25T10:08:00", "10:08 AM"],
        ]);
      }
      await checkReceipt();
      await userEvent.click(await page.findByRole("link", result));
      await page.findByRole("heading", { name: "Plan" });
      await userEvent.click(
        await page.findByRole("button", { name: /^Check plan limits again/u }),
      );
      await checkReceipt();
    },
  };
}

function correctedStory(phone = false): Story {
  return {
    args: { state: "corrected", phone },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
    async play({ canvasElement }) {
      const page = within(canvasElement.ownerDocument.body);
      const reply =
        "Check the signed sheet first, then compare the public page.";
      const receipts = { name: "Suggestion receipts" };
      async function checkReceipt() {
        const trail = await page.findByRole("list", receipts);
        const panel = trail.closest<HTMLElement>('article, [role="dialog"]');
        if (!panel) throw new Error("The receipt belongs to the open record");
        const record = within(panel);
        await expect(record.getByText("Correction sent")).toBeVisible();
        await expect(record.getByText("Reply suggestion")).toBeVisible();
        await expect(record.getByText(reply)).toBeVisible();
        await expect(
          record.getByText("Elena Ortiz", { exact: true }),
        ).toBeVisible();
        await expect(record.getByText("Harbor", { exact: true })).toBeVisible();
        const asked =
          "Compare the public Plans page with the signed plan sheet before sending.";
        // The words sit in their own <bdi>, between the quotation marks.
        const quoted = record.getByText(asked);
        await expect(quoted).toBeVisible();
        await expect(quoted.parentElement).toHaveTextContent(`“${asked}”`);
        await expect(
          record.getByText("\u2068Check plan limits again\u2069 · Revision 3", {
            exact: true,
          }),
        ).toBeVisible();
        await expect(
          within(trail).getByText(
            "Understood as “I’ll verify the live Plans page against our signed sheet before the send.”",
          ),
        ).toBeVisible();
        await expect(
          [...trail.querySelectorAll("time")].map((time) => [
            time.dateTime,
            time.textContent,
          ]),
        ).toEqual([
          ["2026-11-25T10:00:00", "Nov 25, 10:00 AM"],
          ["2026-11-25T10:02:00", "10:02 AM"],
          ["2026-11-25T10:03:00", "10:03 AM"],
        ]);
      }
      await userEvent.click(await page.findByTestId("receipt-correct"));
      const editor = await page.findByTestId("goal-suggestion-editor");
      const form = editor.closest("form");
      if (!form) throw new Error("Missing suggestion form");
      await userEvent.click(within(form).getByTestId("goal-suggestion-send"));
      await expect(await within(form).findByRole("alert")).toHaveTextContent(
        "Enter a suggestion.",
      );
      await expect(editor).toHaveFocus();
      await userEvent.type(editor, " ");
      await userEvent.click(page.getByTestId("goal-suggestion-send"));
      await expect(editor).toHaveAttribute("aria-invalid", "true");
      await userEvent.type(editor, reply);
      await userEvent.click(page.getByTestId("goal-suggestion-send"));
      await checkReceipt();
      await userEvent.click(page.getByTestId("live-record-close"));
      await waitFor(() =>
        expect(page.queryByRole("list", receipts)).not.toBeInTheDocument(),
      );
      await userEvent.click(await page.findByTestId("live-pursuit-plan"));
      await userEvent.click(await page.findByTestId("live-open-plan"));
      await page.findByRole("heading", { name: "Plan" });
      await userEvent.click(
        await page.findByRole("button", { name: /^Check plan limits again/u }),
      );
      await checkReceipt();
    },
  };
}

export const Sent: Story = { name: "Suggestion sent", args: { state: "sent" } };

export const SentPhone: Story = {
  name: "Suggestion sent on a phone",
  args: { state: "sent", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PickedUp: Story = {
  name: "Suggestion picked up",
  args: { state: "picked-up" },
};

export const PickedUpPhone: Story = {
  name: "Suggestion picked up on a phone",
  args: { state: "picked-up", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Understood: Story = {
  name: "Suggestion read back",
  args: { state: "understood" },
};

export const UnderstoodPhone: Story = {
  name: "Suggestion read back on a phone",
  args: { state: "understood", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Addressed: Story = {
  name: "Suggestions and their receipts",
  args: { state: "addressed" },
};

export const AddressedPhone: Story = {
  name: "Addressed on a phone",
  args: { state: "addressed", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Withdrawn: Story = {
  name: "Withdrawn",
  args: { state: "withdrawn" },
};

export const WithdrawnPhone: Story = {
  name: "Withdrawn on a phone",
  args: { state: "withdrawn", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AddressedRoundTrip: Story = {
  ...addressedRoundTrip(),
  name: "Addressed after opening Plan",
};

export const AddressedRoundTripPhone: Story = {
  ...addressedRoundTrip(true),
  name: "Addressed after opening Plan on a phone",
};

export const Corrected: Story = {
  ...correctedStory(),
  name: "Correction sent",
};

export const CorrectedPhone: Story = {
  ...correctedStory(true),
  name: "Correction sent on a phone",
};

export const AddressedWithoutReadBack: Story = {
  name: "Addressed Without Read Back",
  args: { state: "addressed-without-read-back" },
};

export const AddressedWithoutReadBackPhone: Story = {
  name: "Addressed Without Read Back on a phone",
  args: { state: "addressed-without-read-back", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AddressedWithDecision: Story = {
  name: "Addressed With Decision",
  args: { state: "addressed-with-decision" },
};

export const AddressedWithDecisionPhone: Story = {
  name: "Addressed With Decision on a phone",
  args: { state: "addressed-with-decision", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
