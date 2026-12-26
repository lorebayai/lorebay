"use client";

import { useTranslations } from "#translator";
import { Undo2 } from "lucide-react";
import { type RefCallback } from "react";
import { Icon } from "../../../icon";
import {
  Toast,
  ToastAction,
  ToastTitle,
  type ToastRegionProps,
} from "../../../primitives/toast";
import styles from "./connected-tools.module.css";

export const disconnectFeedback = "connected-tools-disconnect";

function ConnectedToolsToast({
  id,
  focus,
}: {
  id: string;
  focus?: RefCallback<HTMLButtonElement>;
}) {
  const t = useTranslations();
  return (
    <Toast
      className={styles.undoToast}
      data-board-toast-center=""
      data-connected-tools-feedback={id}
    >
      <ToastTitle />
      <ToastAction ref={focus}>
        <span className={styles.undo}>
          <Icon icon={Undo2} />
          <span>{t("ui.agents.agentDecision.undo")}</span>
        </span>
      </ToastAction>
    </Toast>
  );
}

export const renderConnectedToolsToast: NonNullable<
  ToastRegionProps["children"]
> = (item) => {
  const { data } = item;
  if (
    !data ||
    typeof data !== "object" ||
    !("kind" in data) ||
    data.kind !== disconnectFeedback
  )
    return null;
  const focus =
    "focus" in data && typeof data.focus === "function"
      ? (data.focus as RefCallback<HTMLButtonElement>)
      : undefined;
  return <ConnectedToolsToast id={item.id} focus={focus} />;
};
