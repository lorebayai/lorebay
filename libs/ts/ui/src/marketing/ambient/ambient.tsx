"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { Pause, Play } from "lucide-react";
import {
  useEffect,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import { IconButton } from "../../primitives/icon-button";
import { partClassName } from "../../styles/part-class-name";
import styles from "./ambient.module.css";

export type AmbientProps = Omit<PartProps<"div">, "children"> & {
  children: ReactNode;
  pauseLabel: string;
  playLabel: string;
  defaultPaused?: boolean;
};

function subscribeToPageVisibility(notify: () => void) {
  document.addEventListener("visibilitychange", notify);
  return () => {
    document.removeEventListener("visibilitychange", notify);
  };
}

export function Ambient({
  children,
  pauseLabel,
  playLabel,
  defaultPaused,
  className,
  render,
  ...props
}: AmbientProps) {
  const [element, setElement] = useState<Element | null>(null);
  const [visibleElement, setVisibleElement] = useState<Element | null>(null);
  const [paused, setPaused] = useState(defaultPaused ?? false);
  const pageVisible = useSyncExternalStore(
    subscribeToPageVisibility,
    () => document.visibilityState === "visible",
    () => false,
  );

  useEffect(() => {
    if (!element || typeof IntersectionObserver === "undefined") return;

    let active = true;
    const observer = new IntersectionObserver(
      (entries) => {
        const entry = entries.at(-1);
        if (active && entry)
          setVisibleElement(entry.isIntersecting ? element : null);
      },
      { threshold: 0 },
    );
    observer.observe(element);

    return () => {
      active = false;
      observer.disconnect();
    };
  }, [element]);

  const onScreen = element !== null && visibleElement === element;
  const running = onScreen && pageVisible && !paused;
  const own = {
    ref: setElement,
    className: partClassName(styles.ambient, className),
  };

  return renderElement(
    "div",
    {
      ...mergeProps(own, props),
      "data-ambient": "",
      "data-running": running ? "" : undefined,
      children: (
        <>
          {children}
          <IconButton
            className={styles.control}
            data-ambient-control=""
            variant="secondary"
            size="sm"
            icon={paused ? Play : Pause}
            label={paused ? playLabel : pauseLabel}
            onClick={() => {
              setPaused((value) => !value);
            }}
          />
        </>
      ),
    },
    render,
  );
}
