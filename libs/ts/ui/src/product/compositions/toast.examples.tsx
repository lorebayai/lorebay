import {
  cloneElement,
  useLayoutEffect,
  useRef,
  useState,
  type ComponentProps,
  type CSSProperties,
  type ReactElement,
  type ReactNode,
} from "react";
import type { ToastRegionProps } from "../../primitives/toast";
import { cx } from "../../styles/cx";
import { PhoneStoryShell } from "../story-data/phone-story-shell";
import frameStyles from "./interactive-phone-stories.module.css";
import styles from "./toast-stories.module.css";

export function PhoneToastShell({
  children,
  className,
  region,
  ...shell
}: Omit<ComponentProps<typeof PhoneStoryShell>, "children"> & {
  children: ReactNode;
  className?: string;
  region: ReactElement<ToastRegionProps>;
}) {
  const frame = useRef<HTMLDivElement>(null);
  const [position, setPosition] = useState<CSSProperties>();

  useLayoutEffect(() => {
    if (CSS.supports("bottom", "anchor(top)")) return;
    const container = frame.current;
    if (!container) return;
    const dock = container.querySelector('nav[data-shell-nav="sections"]');
    if (!dock) return;

    const measure = () => {
      const box = dock.getBoundingClientRect();
      setPosition({
        "--story-toast-left": `${String(box.left)}px`,
        "--story-toast-bottom": `${String(window.innerHeight - box.top)}px`,
        "--story-toast-width": `${String(box.width)}px`,
      } as CSSProperties);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(container);
    observer.observe(dock);
    window.addEventListener("resize", measure);
    window.addEventListener("scroll", measure, true);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", measure);
      window.removeEventListener("scroll", measure, true);
    };
  }, []);

  return (
    <div
      ref={frame}
      className={cx(frameStyles.frame, styles.toastFrame, className)}
    >
      <PhoneStoryShell {...shell}>
        {children}
        {cloneElement(region, {
          className: styles.toastRegion,
          style: position,
        })}
      </PhoneStoryShell>
    </div>
  );
}
