import { world } from "@lorebay/ui/story-data";
import type { Meta, StoryObj } from "@storybook/react-vite";

import type { TaskOutcomeItem } from "../../../../api/tasks";
import { routePath } from "../../../../routes";
import { everySurface, sampleNavigation } from "../../../../sample/frame";
import { sampleBases } from "../../../../sample/ways-in";
import { TaskOutcomesView } from "./task-outcomes-view";

function required<T>(value: T | undefined): T {
  if (value === undefined) throw new Error("Missing story fixture");
  return value;
}

const readAt = Date.parse("2026-11-21T16:00:00Z");
const space = required(world.spaces[1]);
const namespace = world.org.slug;

const navigation = sampleNavigation({
  namespace: {
    id: world.org.id,
    name: world.org.name,
    initial: world.org.initial,
    href: routePath("namespace", { namespace }),
  },
  spaces: [
    {
      id: space.id,
      name: space.name,
      icon: space.icon,
      tint: space.tint,
      waiting: 0,
      changed: false,
      href: routePath("space", { namespace, space: space.id }),
      lead: true,
    },
  ],
  released: everySurface,
});

const scene = {
  namespace,
  spaceId: space.id,
  spaceSlug: space.id,
  navigation,
};

const scout = required(world.agents[0]);
const harbor = required(world.agents[1]);
const quill = required(world.agents[2]);
const refunds = required(world.tasks[0]);
const invoice = required(world.tasks[1]);
const discount = required(world.tasks[2]);
const launch = required(world.tasks[3]);

const sampleOutcomes: readonly TaskOutcomeItem[] = [
  {
    id: "outcome-1",
    kind: "failed",
    at: "2026-11-21T15:32:00Z",
    task: { id: launch.id, key: launch.key, title: launch.title },
    result: null,
    agent: { id: harbor.id, name: harbor.name },
    reason_code: "failed_by_agent",
    reason: launch.now,
  },
  {
    id: "outcome-2",
    kind: "returned",
    at: "2026-11-21T14:10:00Z",
    task: { id: refunds.id, key: refunds.key, title: refunds.title },
    result: { id: "result-refunds-1", version: 2 },
    agent: { id: harbor.id, name: harbor.name },
    reason_code: "needs_evidence",
    reason: refunds.now,
  },
  {
    id: "outcome-3",
    kind: "returned",
    at: "2026-11-21T12:45:00Z",
    task: { id: refunds.id, key: refunds.key, title: refunds.title },
    result: { id: "result-refunds-1", version: 2 },
    agent: { id: harbor.id, name: harbor.name },
    reason_code: null,
    reason: null,
  },
  {
    id: "outcome-4",
    kind: "declined",
    at: "2026-11-21T10:15:00Z",
    task: { id: invoice.id, key: invoice.key, title: invoice.title },
    result: { id: "result-invoice-1", version: 1 },
    agent: { id: scout.id, name: scout.name },
    reason_code: "duplicate",
    reason: null,
  },
  {
    id: "outcome-5",
    kind: "returned",
    at: "2026-11-20T18:00:00Z",
    task: { id: discount.id, key: discount.key, title: discount.title },
    result: { id: "result-discount-1", version: 1 },
    agent: null,
    reason_code: "incomplete",
    reason: `${discount.now}. ${refunds.now}. ${invoice.now}.`,
  },
  {
    id: "outcome-6",
    kind: "declined",
    at: "2026-11-19T09:00:00Z",
    task: { id: discount.id, key: discount.key, title: discount.title },
    result: { id: "result-discount-2", version: 1 },
    agent: { id: quill.id, name: quill.name },
    reason_code: "wrong_approach",
    reason: discount.now,
  },
];

const meta = {
  title: "Spaces/Tasks/Task outcomes",
  component: TaskOutcomesView,
  parameters: { layout: "padded" },
  decorators: [
    (Story) => (
      <main>
        <Story />
      </main>
    ),
  ],
  args: {
    scene,
    webBase: sampleBases.web,
    items: sampleOutcomes,
    readAt,
    phone: false,
    loadState: "more",
    onLoadMore: () => {},
  },
} satisfies Meta<typeof TaskOutcomesView>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Filled: Story = {
  name: "Returned and failed",
};

export const FilledRtl: Story = {
  tags: ["rtl"],
  name: "Returned and failed (RTL)",
};

export const FilledPhone: Story = {
  name: "Returned and failed on a phone",
  args: { phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Empty: Story = {
  name: "Empty",
  args: { items: [], loadState: undefined, onLoadMore: undefined },
};

export const EmptyPhone: Story = {
  name: "Empty on a phone",
  args: {
    items: [],
    phone: true,
    loadState: undefined,
    onLoadMore: undefined,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const LoadFailed: Story = {
  name: "Older page failed",
  args: { loadState: "failed" },
};
