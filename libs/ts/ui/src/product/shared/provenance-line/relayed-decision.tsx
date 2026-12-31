"use client";

import { useTranslations } from "#translator";
import { useEffect, useRef, useState, type ReactNode } from "react";
import {
  PhoneSheet,
  PhoneSheetContent,
  PhoneSheetTrigger,
} from "../../../patterns/phone-sheet";
import { Button } from "../../../primitives/button";
import { DrawerClose } from "../../../primitives/drawer";
import {
  Popover,
  PopoverClose,
  PopoverContent,
  PopoverDescription,
  PopoverTitle,
  PopoverTrigger,
} from "../../../primitives/popover";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { cx } from "../../../styles/cx";
import { StatusLabel } from "../status-label";
import { ProvenanceLine } from "./provenance-line";
import { ProvenanceUndo } from "./provenance-undo";
import styles from "./provenance-line.module.css";

export type RelayedDecisionProps = {
  title: string;
  context: string;
  mark: ReactNode;
  outcome: "answered" | "approved";
  actor: string;
  date: string;
  takenBackDate: string;
  channel: string;
  reply: { relay: ReactNode; label: string; text: string };
  effect?: { title: string; description: string };
  confirmationPresentation?: "popover" | "sheet" | "auto";
  /** Persists the take back after the ten-second undo window elapses. */
  onTakeBack?: () => void;
  className?: string;
};

export function RelayedDecision({
  title,
  context,
  mark,
  outcome,
  actor,
  date,
  takenBackDate,
  channel,
  reply,
  effect,
  confirmationPresentation = "auto",
  onTakeBack,
  className,
}: RelayedDecisionProps) {
  const t = useTranslations();
  const [phase, setPhase] = useState<"decided" | "held" | "taken">("decided");
  const [announcement, setAnnouncement] = useState<"takenBack" | "undone">();
  const moveFocus = useRef(false);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const sheetRef = useRef<HTMLDivElement>(null);
  const cancelRef = useRef<HTMLButtonElement>(null);
  const undoRef = useRef<HTMLButtonElement>(null);
  const takenRef = useRef<HTMLSpanElement>(null);

  useEffect(() => {
    if (!moveFocus.current) return;
    moveFocus.current = false;
    const target = { decided: triggerRef, held: undoRef, taken: takenRef }[
      phase
    ];
    target.current?.focus({ preventScroll: true });
  }, [phase]);

  function takeBack() {
    moveFocus.current = true;
    setPhase("held");
    setAnnouncement("takenBack");
  }

  function undo() {
    moveFocus.current = true;
    setPhase("decided");
    setAnnouncement("undone");
  }

  function commit() {
    moveFocus.current = document.activeElement === undoRef.current;
    setPhase("taken");
    setAnnouncement(undefined);
    onTakeBack?.();
  }

  const trigger = (
    <Button
      ref={triggerRef}
      type="button"
      size="md"
      className={styles.triggerFull}
      onClick={effect ? undefined : takeBack}
    >
      {t("ui.compositions.relayedDecision.notMe")}
    </Button>
  );
  const sheet = confirmationPresentation === "sheet";
  const confirmationButtonSize = sheet ? "touch" : "sm";
  const cancel = (
    <Button
      ref={cancelRef}
      type="button"
      size={confirmationButtonSize}
      data-cancel=""
    />
  );
  const confirm = (
    <Button
      type="button"
      size={confirmationButtonSize}
      variant="danger"
      onClick={takeBack}
    >
      {t("ui.compositions.relayedDecision.takeItBack")}
    </Button>
  );
  const confirmActions = (close: ReactNode, stacked: boolean) => (
    <div className={styles.confirmActions} data-stacked={stacked || undefined}>
      {stacked ? confirm : close}
      {stacked ? close : confirm}
    </div>
  );

  return (
    <div className={cx(styles.decision, className)}>
      <div className={styles.decisionHead}>
        {mark}
        <div className={styles.decisionTitle}>
          {title}
          <small>{context}</small>
        </div>
        <StatusLabel
          object="request"
          state={phase === "decided" ? outcome : "taken-back"}
        />
      </div>
      {phase === "held" && (
        <ProvenanceUndo undoRef={undoRef} onUndo={undo} onCommit={commit} />
      )}
      {phase === "taken" && (
        <ProvenanceLine
          ref={takenRef}
          tabIndex={-1}
          segments={[
            {
              kind: "text",
              text: t.rich("ui.compositions.relayedDecision.decided", {
                outcome: "takenBack",
                actor,
                date: takenBackDate,
                strong: (chunks) => <strong>{chunks}</strong>,
                v: (value) => <bdi>{value}</bdi>,
              }),
            },
          ]}
        />
      )}
      {phase === "decided" && (
        <>
          <ProvenanceLine
            segments={[
              {
                kind: "text",
                text: t.rich("ui.compositions.relayedDecision.decided", {
                  outcome,
                  actor,
                  date,
                  strong: (chunks) => <strong>{chunks}</strong>,
                  v: (value) => <bdi>{value}</bdi>,
                }),
              },
              { kind: "channel", text: channel },
            ]}
          />
          <figure className={styles.reply}>
            <figcaption>
              {reply.relay}
              <span>{reply.label}</span>
            </figcaption>
            <blockquote>
              “<bdi>{reply.text}</bdi>”
            </blockquote>
          </figure>
          <div className={styles.actions}>
            {!effect ? (
              trigger
            ) : sheet ? (
              <PhoneSheet
                onOpenChangeComplete={(open) => {
                  const panel = sheetRef.current;
                  // Touch opens the sheet with focus on its surface.
                  if (open && panel?.ownerDocument.activeElement === panel) {
                    cancelRef.current?.focus({ preventScroll: true });
                  }
                }}
              >
                <PhoneSheetTrigger render={trigger} />
                <PhoneSheetContent
                  ref={sheetRef}
                  title={effect.title}
                  context={effect.description}
                  initialFocus="[data-cancel]"
                >
                  {confirmActions(
                    <DrawerClose render={cancel}>
                      {t("ui.compositions.relayedDecision.cancel")}
                    </DrawerClose>,
                    true,
                  )}
                </PhoneSheetContent>
              </PhoneSheet>
            ) : (
              <Popover presentation={confirmationPresentation}>
                <PopoverTrigger render={trigger} />
                <PopoverContent
                  initialFocus="[data-cancel]"
                  render={(part, { presentation }) => (
                    <div {...part}>
                      <PopoverTitle>{effect.title}</PopoverTitle>
                      <PopoverDescription>
                        {effect.description}
                      </PopoverDescription>
                      {confirmActions(
                        <PopoverClose render={cancel}>
                          {t("ui.compositions.relayedDecision.cancel")}
                        </PopoverClose>,
                        presentation === "sheet",
                      )}
                    </div>
                  )}
                />
              </Popover>
            )}
          </div>
        </>
      )}
      <VisuallyHidden role="status">
        {announcement === "takenBack"
          ? t("ui.compositions.relayedDecision.takenBackAnnouncement")
          : announcement === "undone"
            ? t("ui.compositions.relayedDecision.undoneAnnouncement")
            : undefined}
      </VisuallyHidden>
    </div>
  );
}
