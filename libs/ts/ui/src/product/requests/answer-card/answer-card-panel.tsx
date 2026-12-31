"use client";

import { useTranslations } from "#translator";
import {
  useCallback,
  useLayoutEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type Key,
  type ReactNode,
  type RefObject,
} from "react";
import { SidePanel } from "../../../patterns/side-panel";
import { requestKindLabel } from "../request-chip/request-chip";
import {
  AnswerCardContent,
  hasDecision,
  type AnswerCardProps,
} from "./answer-card";
import styles from "./answer-card.module.css";

export type AnswerCardPanelProps = {
  /** Use host-managed decisions to preserve a pending pick across drawer and phone mounts. */
  card: AnswerCardProps;
  contentKey?: Key;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  list: ReactNode;
  returnFocus?: RefObject<HTMLElement | null>;
  phoneBackLabel?: string;
  phoneFooter?: ReactNode;
  /** The panel's accessible name; defaults to the request kind and asker. */
  panelLabel?: string;
  /** The phone header title; defaults to the request kind. */
  phoneTitle?: ReactNode;
  className?: string;
};

const phoneQuery = "(width < 640px)";

export function AnswerCardPanel({
  card,
  contentKey = card.request.id,
  open,
  onOpenChange,
  list,
  returnFocus,
  phoneBackLabel,
  phoneFooter,
  panelLabel,
  phoneTitle,
  className,
}: AnswerCardPanelProps) {
  const t = useTranslations();
  const phoneScope = useRef<HTMLDivElement>(null);
  const dialogScope = useRef<HTMLElement>(null);
  const cardArea = useRef<HTMLDivElement>(null);
  const [decisionFoot, setDecisionFoot] = useState<HTMLDivElement | null>(null);
  const focusOnPhone = useRef<{ option?: string }>(undefined);
  const subscribe = useCallback(
    (update: () => void) => {
      const query = window.matchMedia(phoneQuery);
      const changed = (event: MediaQueryListEvent) => {
        const active = cardArea.current?.ownerDocument.activeElement;
        focusOnPhone.current =
          open &&
          event.matches &&
          active instanceof HTMLElement &&
          cardArea.current?.contains(active)
            ? {
                option: active.closest<HTMLElement>("[data-answer-option]")
                  ?.dataset.answerOption,
              }
            : undefined;
        update();
      };
      query.addEventListener("change", changed);
      return () => {
        query.removeEventListener("change", changed);
      };
    },
    [open],
  );
  const phone = useSyncExternalStore(
    subscribe,
    () => window.matchMedia(phoneQuery).matches,
    () => false,
  );
  useLayoutEffect(() => {
    // The overlay's body and foot are siblings, so number shortcuts listen on the whole dialog.
    dialogScope.current =
      decisionFoot?.closest<HTMLElement>('[role="dialog"]') ?? null;
  }, [decisionFoot]);
  useLayoutEffect(() => {
    const pending = focusOnPhone.current;
    if (!phone || !open || !pending || !decisionFoot) return;
    focusOnPhone.current = undefined;

    const { ownerDocument } = decisionFoot;
    if (ownerDocument.activeElement !== ownerDocument.body) return;
    const option =
      pending.option &&
      Array.from(
        decisionFoot.querySelectorAll<HTMLElement>("[data-answer-option]"),
      ).find((element) => element.dataset.answerOption === pending.option);
    const cardRoot = cardArea.current?.firstElementChild;
    if (option) option.focus({ preventScroll: true });
    if (
      ownerDocument.activeElement === ownerDocument.body &&
      cardRoot instanceof HTMLElement
    ) {
      cardRoot.focus({ preventScroll: true });
    }
  }, [open, phone, decisionFoot]);
  const { kind, asker } = card.request;
  const kindLabel = requestKindLabel(t, kind);
  const props = {
    open,
    onOpenChange,
    contentKey,
    label:
      panelLabel ??
      t("ui.compositions.answerCard.panelLabel", {
        kind: kindLabel,
        asker: asker.name,
      }),
    returnFocus,
    className,
    footer: hasDecision(card) ? (
      <div ref={setDecisionFoot} className={styles.decisionFoot} />
    ) : undefined,
    children: (
      <div ref={cardArea}>
        <AnswerCardContent
          key={contentKey}
          {...card}
          tabIndex={card.tabIndex ?? -1}
          decisionOutlet={{
            element: decisionFoot,
            shortcutScope: phone ? phoneScope : dialogScope,
          }}
        />
      </div>
    ),
  };

  if (phone) {
    return (
      <div ref={phoneScope}>
        <SidePanel
          {...props}
          variant="push"
          list={list}
          phoneBackLabel={
            phoneBackLabel ?? t("ui.compositions.answerCard.inbox")
          }
          phoneFooter={phoneFooter}
          phoneActions={
            <h1 className={styles.phoneTitle}>
              {phoneTitle ??
                (kind === "Goal decision"
                  ? t("ui.compositions.answerCard.decision")
                  : kindLabel)}
            </h1>
          }
        />
      </div>
    );
  }
  return (
    <>
      {list}
      <SidePanel {...props} variant="overlay" />
    </>
  );
}
