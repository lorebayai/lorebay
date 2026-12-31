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
  const giveUp = performance.now() + 2000;
  while (
    marker.getAttribute("data-read-state") !== "read" &&
    performance.now() < giveUp
  )
    await new Promise((frame) => requestAnimationFrame(frame));
}
