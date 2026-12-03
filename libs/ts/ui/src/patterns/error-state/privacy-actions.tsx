"use client";

import {
  Fragment,
  type ReactNode,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import styles from "./error-state.module.css";

const phoneLayout = "(width < 640px)";

export function PrivacyActions({
  back,
  home,
}: {
  back?: ReactNode;
  home?: ReactNode;
}) {
  const actions = useRef<HTMLDivElement>(null);
  const focusedAction = useRef<HTMLElement | null>(null);
  const [phone, setPhone] = useState(false);

  useLayoutEffect(() => {
    const focused = focusedAction.current;
    focusedAction.current = null;
    const container = actions.current;
    const document = container?.ownerDocument;
    if (
      focused &&
      document?.activeElement === document?.body &&
      container?.contains(focused)
    ) {
      focused.focus({ preventScroll: true });
    }
  }, [phone]);

  useLayoutEffect(() => {
    const container = actions.current;
    const view = container?.ownerDocument.defaultView;
    if (!container || !view) return;

    const media = view.matchMedia(phoneLayout);
    const update = () => {
      if (media.matches === phone) return;
      const active = container.ownerDocument.activeElement;
      if (active instanceof view.HTMLElement && container.contains(active)) {
        focusedAction.current = active;
      }
      setPhone(media.matches);
    };

    update();
    media.addEventListener("change", update);
    return () => {
      media.removeEventListener("change", update);
    };
  }, [phone]);

  const actionsInOrder = [
    <Fragment key="back">{back}</Fragment>,
    <Fragment key="home">{home}</Fragment>,
  ];

  return (
    <div ref={actions} className={styles.actions}>
      {phone ? actionsInOrder.reverse() : actionsInOrder}
    </div>
  );
}
