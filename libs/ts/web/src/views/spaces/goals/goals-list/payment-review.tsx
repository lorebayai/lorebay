"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { isTextRead, ReadFirstButton, TextEnd } from "@lorebay/ui/read-first";
import { ReasonField } from "@lorebay/ui/reason-field";
import { Cancel, Modal } from "@lorebay/ui/space-list";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { requestReadKey } from "../../requests/read-first-keys";
import type { Request } from "../../requests/request";
import { keepTogether } from "../../space-words";
import css from "./goals-list-view.module.css";

const isolate = (value: string) => `\u2068${value}\u2069`;
const bdi = (chunks: ReactNode) => <bdi>{chunks}</bdi>;

export function PaymentReview({
  request,
  goalTitle,
  byline,
  phone,
  initialDecline,
  onClose,
  onDecide,
}: {
  request: Request;
  goalTitle: string;
  byline: ReactNode;
  phone: boolean;
  initialDecline: boolean;
  onClose: () => void;
  onDecide: (verb: string, reason?: string) => void;
}) {
  const t = useTranslations();
  const [declining, setDeclining] = useState(initialDecline);
  const [reason, setReason] = useState("");
  const reasonField = useRef<HTMLDivElement>(null);
  const declineButton = useRef<HTMLButtonElement>(null);
  const readKey = requestReadKey(request);
  useEffect(() => {
    if (declining) reasonField.current?.querySelector("textarea")?.focus();
  }, [declining]);

  function cancelDecline() {
    setReason("");
    setDeclining(false);
    requestAnimationFrame(() => declineButton.current?.focus());
  }

  return (
    <Modal
      title={t("web.goalPages.payment.title")}
      phone={phone}
      onClose={onClose}
      scrollBody
      action={
        declining ? (
          <>
            <Cancel onClick={cancelDecline} />
            <Button
              variant="primary"
              onClick={() => {
                onDecide("Declined", reason.trim());
              }}
            >
              {t("web.goalPages.payment.declinePayment")}
            </Button>
          </>
        ) : (
          <>
            <Button
              ref={declineButton}
              onClick={() => {
                setDeclining(true);
              }}
            >
              {t("web.goalPages.payment.decline")}
            </Button>
            <ReadFirstButton
              textKey={readKey}
              variant="primary"
              onClick={() => {
                if (!isTextRead(readKey)) return;
                onDecide("Approved");
              }}
            >
              {t.rich("web.goalPages.payment.approve", {
                amount: request.amount ?? "",
                payee: request.payee ?? "",
                v: bdi,
              })}
            </ReadFirstButton>
          </>
        )
      }
    >
      <div className={css.paymentReview}>
        <div className={css.paymentByline}>
          {byline}
          <small>
            {keepTogether(
              t("web.goalPages.payment.ageAgo", { age: request.age }),
            )}
          </small>
        </div>
        <dl className={css.paymentValues}>
          <div>
            <dt>{t("web.goalPages.payment.amount")}</dt>
            <dd>{request.amount}</dd>
          </div>
          <div>
            <dt>{t("web.goalPages.payment.payee")}</dt>
            <dd>{request.payee}</dd>
          </div>
        </dl>
        {request.askBefore && (
          <p className={css.paymentRule}>
            {keepTogether(`${goalTitle} · ${request.askBefore}`)}
          </p>
        )}
        <div className={css.paymentClaim}>
          <p className={css.paymentRule}>
            {t.rich("web.goalPages.payment.claimBy", {
              asker: request.asker,
              v: bdi,
            })}
          </p>
          <p>
            <strong>{request.question}</strong>
          </p>
          <p dir="auto">{request.meanwhile}</p>
        </div>
        <TextEnd textKey={readKey} />
        {declining && (
          <div
            ref={reasonField}
            onKeyDown={(event) => {
              if (event.key !== "Escape" || event.nativeEvent.isComposing)
                return;
              event.preventDefault();
              event.stopPropagation();
              cancelDecline();
            }}
          >
            <ReasonField
              label={t("web.goalPages.payment.whyDecline")}
              size={phone ? "phone" : "default"}
              options={[]}
              placeholder={t("web.goalPages.payment.goesBackTo", {
                asker: isolate(request.asker),
              })}
              value={{ selectedId: null, text: reason }}
              onValueChange={({ text }) => {
                setReason(text);
              }}
            />
          </div>
        )}
      </div>
    </Modal>
  );
}
