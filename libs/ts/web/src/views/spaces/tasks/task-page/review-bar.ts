import type { TaskView } from "./use-task";

/** A result with a record to open, on its page or in a review sheet. */
export function hasDetails(view: TaskView) {
  return (
    !view.embedded &&
    (view.scene.kind === "result" || view.scene.kind === "delivered")
  );
}

/** A result read as the page: not in a compact card, and not in a review sheet. */
export function isResultPage(view: TaskView) {
  return (
    !view.embedded &&
    view.layout !== "sheet" &&
    (view.scene.kind === "result" || view.scene.kind === "delivered")
  );
}

/** The review waits on a computer, in a bar under the title. */
export function showsReviewBar(view: TaskView) {
  return (
    isResultPage(view) &&
    !view.phone &&
    view.layout !== "panel" &&
    !view.historyRequest &&
    view.decisionAsk?.kind === "verdict"
  );
}
