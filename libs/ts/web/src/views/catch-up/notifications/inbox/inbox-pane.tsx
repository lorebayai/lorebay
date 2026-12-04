import { PhonePane } from "@lorebay/ui/request-pane";
import type { ReactNode, RefObject } from "react";
import css from "./inbox-view.module.css";

export function InboxPane({
  phone,
  open,
  detail,
  status,
  initialFocus,
  title,
  onClose,
  children,
}: {
  phone: boolean;
  open: boolean;
  detail: RefObject<HTMLDivElement | null>;
  status?: string;
  initialFocus?: string;
  title: string;
  onClose: () => void;
  children: ReactNode;
}) {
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
      headerStatus={status}
      close={onClose}
      bodyRef={detail}
      initialFocus={initialFocus}
    >
      {children}
    </PhonePane>
  );
}
