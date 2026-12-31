import { expect, waitFor } from "storybook/test";

import { requiredFixture } from "./required-fixture";

export async function readToEnd(view: {
  findByText: (
    text: string,
    options: { exact: boolean },
  ) => Promise<HTMLElement>;
}) {
  const label = await view.findByText("End of the text", { exact: true });
  const marker = requiredFixture(
    label.closest('[role="note"]'),
    "End of the text",
  );
  marker.scrollIntoView({ block: "center", behavior: "instant" });
  await waitFor(
    async () => {
      await expect(marker).toHaveAttribute("data-read-state", "read");
    },
    { timeout: 60_000 },
  );
}
