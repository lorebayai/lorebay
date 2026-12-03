import { world } from "../../story-data/world";
import type { SelectionAnchor, SuggestionAnchor } from "./anchor-chip";

const refundsTask = world.tasks.find(({ key }) => key === "T-41");
const couponsCheck = world.goals
  .find(({ name }) => name === "Crew pricing page")
  ?.checks.find(({ key }) => key === "C-2");
if (!refundsTask || !couponsCheck)
  throw new Error(
    "Anchor chips need a task and a check to show both kinds of suggestion target.",
  );

export const orderAnchor = {
  kind: "record",
  id: "order-4790",
  objectId: "order:4790",
  title: "Order #4790 matched",
  recordKey: refundsTask.key,
} as const satisfies SuggestionAnchor;

export const couponAnchor = {
  kind: "record",
  id: "check-c-2",
  objectId: "crew-pricing-page:check:old-coupons",
  title: couponsCheck.text,
  recordKey: couponsCheck.key,
} as const satisfies SuggestionAnchor;

export const refundsAnchor = {
  kind: "file",
  id: "refunds-batch-3-v2",
  objectId: "file:refunds-batch-3",
  title: "refunds-batch-3.csv",
  version: { id: "file-version:refunds-batch-3:2", label: "v2" },
} as const satisfies SuggestionAnchor;

export const selectionAnchor = {
  ...refundsAnchor,
  kind: "selection",
  id: "selection:refunds-batch-3:4790",
  text: "4790,210.00,matched",
  textStyle: "code",
} as const satisfies SelectionAnchor;

export const refundsLatest = {
  id: "file-version:refunds-batch-3:3",
  label: "v3",
  href: "#ref-v3",
};
