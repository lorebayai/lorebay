"use client";

import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  BookOpen,
  FileSpreadsheet,
  Pin,
  PinOff,
  Target,
  Wrench,
} from "lucide-react";
import { useId, useLayoutEffect, useRef, useState } from "react";
import { Icon } from "../../icon";
import { Card } from "../card";
import { IconButton } from "../icon-button";
import { Link } from "../link";
import { Tile } from "../tile";
import { Tooltip, TooltipContent, TooltipTrigger } from "../tooltip";
import { Tray, TrayHeader } from "../tray";
import { ToastScene, type ToastSceneProps } from "./toast.examples";
import styles from "./toast-stories.module.css";

const meta = {
  title: "Primitives/Toast",
  component: ToastScene,
  tags: ["autodocs"],
} satisfies Meta<typeof ToastScene>;
export default meta;
type Story = StoryObj;

const pins = [
  {
    name: "Refund policy",
    long: "Refund policy for orders over the $500 cap, with every exception Dana approved this quarter",
    detail: "Knowledge · Customer research",
    icon: BookOpen,
  },
  {
    name: "Vendor payments",
    long: "Vendor payments for every supplier Rowanfield owes before the December 5 close",
    detail: "Goal · Ops & support",
    icon: Target,
  },
  {
    name: "Q4-forecast.xlsx",
    long: "q4-vendor-payments-reconciliation-final-final-v7-signed.pdf",
    detail: "File · Ops & support",
    icon: FileSpreadsheet,
  },
  {
    name: "Customer research",
    long: "カスタマーサポートとオペレーション",
    detail: "Space · 12 people, 4 agents",
    icon: Wrench,
  },
];

type PinActions = Parameters<ToastSceneProps["renderPins"]>;

function PinStandIn({
  unpin,
  dismiss,
  phone,
  worst,
  disabled,
}: {
  unpin: PinActions[0];
  dismiss: PinActions[1];
  phone?: boolean;
  worst?: boolean;
  disabled?: boolean;
}) {
  const id = useId();
  const [removed, setRemoved] = useState<string[]>([]);
  const [restored, setRestored] = useState<string[]>([]);
  const buttons = useRef(new Map<string, HTMLButtonElement>());
  const emptyButton = useRef<HTMLButtonElement>(null);
  const nextFocus = useRef<string | null | undefined>(undefined);

  useLayoutEffect(() => {
    if (nextFocus.current === undefined) return;
    const target = nextFocus.current
      ? buttons.current.get(nextFocus.current)
      : emptyButton.current;
    target?.focus({ preventScroll: true });
    nextFocus.current = undefined;
  }, [removed]);

  function restore(names: string[]) {
    nextFocus.current = names[0];
    setRestored(names);
    setRemoved((current) => current.filter((name) => !names.includes(name)));
  }

  function remove(name: string, title: string) {
    const visible = pins
      .map((pin) => pin.name)
      .filter((pin) => !removed.includes(pin));
    const index = visible.indexOf(name);
    if (document.activeElement === buttons.current.get(name)) {
      nextFocus.current = visible[index + 1] ?? visible[index - 1] ?? null;
    }
    setRestored((current) => current.filter((pin) => pin !== name));
    setRemoved((current) => [...current, name]);
    unpin(title, () => {
      restore([name]);
    });
  }

  return (
    <Tray aria-labelledby={id}>
      <TrayHeader icon={Pin} heading={<h3 id={id}>Pinned</h3>} />
      <Card size="tight" className={styles.sheet}>
        <ul className={styles.list} aria-label="Pinned">
          {pins.map(({ name, long, detail, icon }) => {
            const title = worst ? long : name;
            const gone = removed.includes(name);
            const button = (
              <IconButton
                icon={PinOff}
                label={`Unpin ${title}`}
                ref={(element) => {
                  if (element) buttons.current.set(name, element);
                  else buttons.current.delete(name);
                }}
                size="sm"
                disabled={disabled}
                onClick={() => {
                  remove(name, title);
                }}
              />
            );
            return (
              <li
                className={styles.item}
                key={name}
                inert={gone}
                data-removed={gone ? "" : undefined}
              >
                <div>
                  <div
                    className={styles.row}
                    data-restored={restored.includes(name) ? "" : undefined}
                  >
                    <span className={styles.lead}>
                      {icon === Wrench ? (
                        <Tile size="sm" icon={icon} />
                      ) : (
                        <Icon icon={icon} size="md" />
                      )}
                    </span>
                    <span className={styles.words}>
                      <strong>{title}</strong>
                      <small>{detail}</small>
                    </span>
                    {phone ? (
                      button
                    ) : (
                      <Tooltip>
                        <TooltipTrigger render={button} />
                        <TooltipContent>Unpin</TooltipContent>
                      </Tooltip>
                    )}
                  </div>
                </div>
              </li>
            );
          })}
        </ul>
        {removed.length === pins.length && (
          <p className={styles.empty}>
            Nothing pinned.{" "}
            <Link
              render={<button type="button" ref={emptyButton} />}
              onClick={() => {
                dismiss();
                restore(pins.map((pin) => pin.name));
              }}
            >
              Put them back
            </Link>
          </p>
        )}
      </Card>
    </Tray>
  );
}

function ToastExample(props: {
  phone?: boolean;
  worst?: boolean;
  disabled?: boolean;
}) {
  return (
    <ToastScene
      {...props}
      renderPins={(unpin, dismiss) => (
        <PinStandIn {...props} unpin={unpin} dismiss={dismiss} />
      )}
    />
  );
}

const phone = {
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const DesktopStack: Story = { render: () => <ToastExample /> };
export const OnPhone: Story = {
  ...phone,
  render: () => <ToastExample phone />,
};
export const LongContent: Story = {
  ...phone,
  render: () => <ToastExample phone worst />,
};
export const Disabled: Story = { render: () => <ToastExample disabled /> };
