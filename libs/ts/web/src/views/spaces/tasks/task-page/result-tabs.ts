import type { TabId, TaskPageViewProps } from "./use-task";

const order: readonly TabId[] = ["result", "files", "tested", "details"];

export function resultTabs(
  props: Pick<
    TaskPageViewProps,
    "content" | "documents" | "tested" | "confidence" | "details"
  >,
  kind: "result" | "delivered",
  hasReview: boolean,
) {
  if (kind === "result") return order;
  const { delivered, history } = props.content;
  const hasResult =
    Boolean(delivered?.document || delivered?.markdown) ||
    hasReview ||
    Boolean(history?.length);
  const hasTested =
    Boolean(props.details) ||
    props.tested.length > 0 ||
    Boolean(props.confidence?.words);
  return order.filter(
    (id) => (id !== "result" || hasResult) && (id !== "tested" || hasTested),
  );
}

export function shownTab(tabs: readonly TabId[], tab: TabId): TabId {
  return tabs.find((id) => id === tab) ?? tabs[0] ?? "details";
}
