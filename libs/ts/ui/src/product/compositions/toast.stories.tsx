"use client";

import { longForecast } from "../story-data/task-list-examples";

import type { Meta, StoryObj } from "@storybook/react-vite";
import { useLayoutEffect, useRef, useState } from "react";
import {
  ToastScene,
  type ToastSceneProps,
} from "../../primitives/toast/toast.examples";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { PinnedList, type PinnedItem } from "../shared/pin-button";
import { world } from "../story-data/world";
import { PhoneToastShell } from "./toast.examples";

function pinnedItems(worst: boolean): PinnedItem[] {
  const entry = world.knowledge.find(({ title }) => title === "Refund policy");
  const goal = world.goals.find(({ name }) => name === "Vendor payments");
  const file = world.files.find(({ name }) => name === "Q4-forecast.xlsx");
  const ops = world.spaces.find(({ id }) => id === "research");
  const finance = world.spaces.find(({ id }) => id === "ops");
  if (!entry || !goal || !file || !ops || !finance) {
    throw new Error("The toast example requires sample pinned items.");
  }

  return [
    {
      id: "refund-policy",
      name: worst
        ? "Refund policy for orders over the $500 cap, with every exception Dana approved this quarter"
        : entry.title,
      kind: "Knowledge",
      space:
        world.spaces.find(({ id }) => id === entry.space)?.name ?? entry.space,
      pinnedBy: world.me.name,
      pinned: true,
    },
    {
      id: goal.key,
      name: worst
        ? "Vendor payments for every supplier Rowanfield owes before the December 5 close"
        : goal.name,
      kind: "Goal",
      space: finance.name,
      pinnedBy: goal.owner,
      pinned: true,
    },
    {
      id: worst ? longForecast.id : file.id,
      name: worst ? longForecast.name : file.name,
      kind: "File",
      space: finance.name,
      pinnedBy: worst ? longForecast.by : file.by,
      pinned: true,
    },
    {
      id: ops.id,
      name: worst ? "カスタマーサポートとオペレーション" : ops.name,
      kind: "Space",
      space: `${String(ops.people)} people, ${String(ops.agents)} agents`,
      pinnedBy: world.me.name,
      pinned: true,
    },
  ];
}

function PinnedExample({
  worst,
  unpin,
}: {
  worst: boolean;
  unpin: Parameters<ToastSceneProps["renderPins"]>[0];
}) {
  const [items, setItems] = useState(() => pinnedItems(worst));
  const list = useRef<HTMLDivElement>(null);
  const restoreFocus = useRef<string | null>(null);

  useLayoutEffect(() => {
    const name = restoreFocus.current;
    if (!name) return;
    const button = [...(list.current?.querySelectorAll("button") ?? [])].find(
      (element) => element.getAttribute("aria-label") === `Unpin ${name}`,
    );
    button?.focus({ preventScroll: true });
    restoreFocus.current = null;
  }, [items]);

  function setPinned(id: string, pinned: boolean) {
    setItems((current) =>
      current.map((item) => (item.id === id ? { ...item, pinned } : item)),
    );
  }

  return (
    <div ref={list}>
      <PinnedList
        items={items}
        onPinnedChange={(id, pinned) => {
          setPinned(id, pinned);
          const item = items.find((entry) => entry.id === id);
          if (!pinned && item) {
            unpin(item.name, () => {
              restoreFocus.current = item.name;
              setPinned(id, true);
            });
          }
        }}
      />
    </div>
  );
}

function ToastComposition({
  phone = false,
  worst = false,
}: {
  phone?: boolean;
  worst?: boolean;
}) {
  return (
    <ToastScene
      phone={phone}
      renderFrame={
        phone
          ? (body, region) => (
              <PhoneToastShell region={region}>
                <VisuallyHidden render={<h1 />}>Home</VisuallyHidden>
                {body}
              </PhoneToastShell>
            )
          : undefined
      }
      renderPins={(unpin) => <PinnedExample worst={worst} unpin={unpin} />}
    />
  );
}

const meta = {
  title: "Product/Compositions/Toast",
  component: ToastComposition,
} satisfies Meta<typeof ToastComposition>;
export default meta;
type Story = StoryObj<typeof meta>;

export const DesktopStack: Story = {};

export const OnPhone: Story = {
  args: { phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { layout: "fullscreen" },
};

export const LongContent: Story = {
  ...OnPhone,
  args: { phone: true, worst: true },
};
