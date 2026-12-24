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

/** With nothing tested, only a review waiting on the reader says so: they decide on it. */
export function showsTested(view: TaskView) {
  return (
    view.tested.length > 0 ||
    (view.canDecideResult && view.decisionAsk?.kind === "verdict")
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

/** The review dock waits on the phone above navigation while a review waits on the reader. */
export function showsReviewDock(view: TaskView) {
  return (
    view.phone &&
    !view.embedded &&
    (view.scene.kind === "result" || view.scene.kind === "delivered") &&
    !view.historyRequest &&
    view.canDecideResult &&
    view.decisionAsk?.kind === "verdict"
  );
}
