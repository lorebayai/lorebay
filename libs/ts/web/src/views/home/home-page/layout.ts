export type LayoutItem = {
  id: string;
  kind: string;
  size: "S" | "M" | "L";
  space?: string;
  scope?: readonly string[];
  /** Space the widget was added from. Editing filters leaves its subject in place. */
  subjectSpaceId?: string;
};

export type TemplateOption = {
  id: string;
  name: string;
  job: string;
  items: readonly LayoutItem[];
};

const balancedOrder = [
  "waiting",
  "goals",
  "agents",
  "changes",
  "week",
  "results",
  "cant-open",
];

export function balance(items: readonly LayoutItem[]) {
  return [...items].sort(
    (a, b) => balancedOrder.indexOf(a.kind) - balancedOrder.indexOf(b.kind),
  );
}
