import type { Meta, StoryObj } from "@storybook/react-vite";
import { StateChip } from "../state-chip";
import {
  DrillInExample,
  TreeExample,
  type TreeExampleState,
} from "./tree-examples";

const meta = { title: "Primitives/Tree" } satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

const stale = <StateChip>Stale</StateChip>;

function desktop(state: TreeExampleState, narrow?: boolean): Story {
  return {
    render: () => <TreeExample state={state} narrow={narrow} stale={stale} />,
  };
}

function phone(path?: readonly string[]): Story {
  return {
    globals: { viewport: { value: "phone", isRotated: false } },
    render: () => <DrillInExample path={path} stale={stale} />,
  };
}

export const WithCounts = desktop("default");
export const NarrowSidebar = desktop("default", true);
export const WorstCase = desktop("worst");
export const NarrowWorstCase = desktop("worst", true);
export const Empty = desktop("empty");
export const Loading = desktop("loading");
export const Disabled = desktop("disabled");
export const PhoneRoot = phone([]);
export const PhonePolicies = phone();
export const PhoneRefunds = phone(["policies", "refunds"]);
