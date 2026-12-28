import { requiredFixture } from "./required-fixture";

export async function readToEnd(view: {
  findByText: (
    text: string,
    options: { exact: boolean },
  ) => Promise<HTMLElement>;
}) {
  const label = await view.findByText("End of the text", { exact: true });
  requiredFixture(
    label.closest('[role="note"]'),
    "End of the text",
  ).scrollIntoView({
    block: "center",
    behavior: "instant",
  });
}
