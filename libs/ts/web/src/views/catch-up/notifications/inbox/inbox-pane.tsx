import { PhonePane } from "@lorebay/ui/request-pane";
import { useLayoutEffect, type ReactNode, type RefObject } from "react";
import css from "./inbox-view.module.css";

export function InboxPane({
  phone,
  open,
  detail,
  status,
  positionLabel,
  moreActions,
  initialFocus,
  title,
  onClose,
  children,
}: {
  phone: boolean;
  open: boolean;
  detail: RefObject<HTMLDivElement | null>;
  status?: string;
  positionLabel?: string;
  moreActions?: ReactNode;
  initialFocus?: string;
  title: string;
  onClose: () => void;
  children: ReactNode;
}) {
  useLayoutEffect(() => {
    // CSS can't tell where the pane starts: the frame and notices above it vary.
    const pane = detail.current;
    const split = pane?.parentElement;
    if (phone || !split) return;
    const measure = () => {
      const top = split.getBoundingClientRect().top + window.scrollY;
      pane.style.setProperty("--pane-start", `${String(top)}px`);
    };
    measure();
    // A frame later, since the card's new height resizes the page being watched.
    const observer = new ResizeObserver(() => requestAnimationFrame(measure));
    observer.observe(document.body);
    return () => {
      observer.disconnect();
    };
  });
  if (!phone)
    return (
      <div ref={detail} className={css.pane}>
        {children}
      </div>
    );
  if (!open) return null;
  return (
    <PhonePane
      title={title}
      positionLabel={positionLabel}
      moreActions={moreActions}
      headerStatus={status}
      close={onClose}
      bodyRef={detail}
      initialFocus={initialFocus}
    >
      {children}
    </PhonePane>
  );
}
