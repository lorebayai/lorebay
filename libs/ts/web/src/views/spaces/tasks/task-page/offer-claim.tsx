import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { CopyButton } from "@lorebay/ui/copy-button";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import type { Translate } from "@lorebay/ui/messages";
import { WaitingNotice, type WaitingAction } from "@lorebay/ui/waiting-card";
import { useState } from "react";
import css from "./decision-dialogs.module.css";

export function OfferCheckFailed({ onRetry }: { onRetry: () => void }) {
  const t = useTranslations();
  return (
    <WaitingNotice heading={t("web.taskOffer.taker.failed")}>
      <Button onClick={onRetry}>{t("web.taskOffer.taker.retry")}</Button>
    </WaitingNotice>
  );
}

function OfferCopy({ text, label }: { text: string; label: string }) {
  const [manual, setManual] = useState(0);
  return (
    <>
      <CopyButton
        text={text}
        label={label}
        persistFailure
        onResult={(result) => {
          setManual((previous) => (result === "copied" ? 0 : previous + 1));
        }}
      />
      {manual > 0 && (
        <ManualCopy key={manual} value={text} label={label} hideFailurePrefix />
      )}
    </>
  );
}

export function claimOfferAction(
  t: Translate,
  task: { key: string; id: string; spaceId: string },
  link?: string,
): WaitingAction {
  const heading = t("web.taskOffer.taker.heading", { key: task.key });
  const reference =
    link ??
    t("web.taskOffer.dialog.taskReference", {
      task: task.id,
      space: task.spaceId,
    });
  const prompt = t("web.taskOffer.taker.claimPrompt", {
    key: task.key,
    reference,
  });
  const label = t("web.taskOffer.dialog.copy");
  const hint = t("web.taskOffer.taker.hint");
  return {
    id: "claim-offer",
    offer: true,
    heading,
    title: undefined,
    detail: (
      <p className={css.promptText} dir="auto">
        {prompt}
      </p>
    ),
    short: heading,
    copyText: prompt,
    openLabel: label,
    hint,
    subtitle: hint,
    actions: <OfferCopy text={prompt} label={label} />,
  };
}
