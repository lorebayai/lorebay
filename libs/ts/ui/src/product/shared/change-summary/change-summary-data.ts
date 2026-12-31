import type { Formats } from "../../../format";
import type { Translate } from "../../../../messages";

export type ChangeSummaryPerson = {
  id: string;
  name: string;
  username?: string;
  organization?: string;
  photo?: string | null;
  isYou?: boolean;
};

export type ChangeSummaryItem = {
  id: string;
  kind: "space" | "private_spaces" | "goal" | "requests";
  label: string;
  spaceName?: string;
  isPrivate?: boolean;
  gainsAccess?: boolean;
};

export type ChangeSummaryRecipient = {
  person: ChangeSummaryPerson;
  items: readonly ChangeSummaryItem[];
};

export function groupChangeRecipients(
  entries: Iterable<readonly [ChangeSummaryPerson, ChangeSummaryItem]>,
) {
  const groups = new Map<
    string,
    { person: ChangeSummaryPerson; items: ChangeSummaryItem[] }
  >();
  for (const [person, item] of entries) {
    const group = groups.get(person.id);
    if (group) group.items.push(item);
    else groups.set(person.id, { person, items: [item] });
  }
  return [...groups.values()];
}

export type ChangeWork = {
  tasksCanceled?: number;
  requestsWithdrawn?: number;
  plannedTasksReturned?: number;
  goalsReleased?: number;
};

export function sumChangeWork(
  entries: readonly ChangeWork[],
): Required<ChangeWork> {
  return entries.reduce<Required<ChangeWork>>(
    (sum, item) => ({
      tasksCanceled: sum.tasksCanceled + (item.tasksCanceled ?? 0),
      requestsWithdrawn: sum.requestsWithdrawn + (item.requestsWithdrawn ?? 0),
      plannedTasksReturned:
        sum.plannedTasksReturned + (item.plannedTasksReturned ?? 0),
      goalsReleased: sum.goalsReleased + (item.goalsReleased ?? 0),
    }),
    {
      tasksCanceled: 0,
      requestsWithdrawn: 0,
      plannedTasksReturned: 0,
      goalsReleased: 0,
    },
  );
}

export function changeWorkLines(t: Translate, work: ChangeWork) {
  const {
    tasksCanceled = 0,
    requestsWithdrawn = 0,
    plannedTasksReturned = 0,
    goalsReleased = 0,
  } = work;
  return [
    tasksCanceled > 0 &&
      t("ui.shared.changeSummary.canceled", { count: tasksCanceled }),
    requestsWithdrawn > 0 &&
      t("ui.shared.changeSummary.withdrawn", { count: requestsWithdrawn }),
    (plannedTasksReturned > 0 || goalsReleased > 0) &&
      t("ui.shared.changeSummary.needsAgent", {
        tasks: plannedTasksReturned,
        goals: goalsReleased,
      }),
  ].filter(Boolean) as string[];
}

export function changeAccessLine(
  t: Translate,
  format: Formats,
  { signIns = 0, cliSignIns = 0, tokens = 0, webhooks = 0 },
) {
  const entries = [
    signIns > 0 && t("ui.shared.changeSummary.signIns", { count: signIns }),
    cliSignIns > 0 &&
      t("ui.shared.changeSummary.cliSignIns", { count: cliSignIns }),
    tokens > 0 && t("ui.shared.changeSummary.tokens", { count: tokens }),
    webhooks > 0 && t("ui.shared.changeSummary.webhooks", { count: webhooks }),
  ].filter(Boolean) as string[];
  const total = signIns + cliSignIns + tokens + webhooks;
  return total
    ? t("ui.shared.changeSummary.accessEnds", {
        entries: format.list(entries, "and"),
        total,
      })
    : undefined;
}

export function changeAccessWarning(
  t: Translate,
  recipients: readonly ChangeSummaryRecipient[],
) {
  const count = recipients.reduce(
    (sum, { items }) =>
      sum +
      items.filter((item) => item.gainsAccess && item.kind === "space").length,
    0,
  );
  return count
    ? t("ui.shared.changeSummary.accessWarning", { count })
    : undefined;
}
