import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { Dock } from "@lorebay/ui/dock";
import { Agent } from "@lorebay/ui/space-list";
import { WaitingCard, type WaitingAction } from "@lorebay/ui/waiting-card";
import { proposedChangesText } from "../review/review-model";
import type { Waiting } from "./model";
import styles from "./knowledge-view.module.css";

export function KnowledgeWaiting({
  waiting,
  phone,
  onOpen,
}: {
  waiting: Waiting;
  phone: boolean;
  onOpen: () => void;
}) {
  const t = useTranslations();
  const name = waiting.entry ?? proposedChangesText(t, waiting.count);
  const title = <bdi>{name}</bdi>;
  const heading =
    waiting.group === "you"
      ? t("web.library.waiting.waitingOnYou")
      : t("web.library.waiting.alsoDecide");
  const subtitle = (
    <>
      {waiting.waitsOn && (
        <>
          {t.rich("web.library.waiting.waitingOnOther", {
            name: waiting.waitsOn,
            person: (chunks) => <bdi>{chunks}</bdi>,
          })}
          {" · "}
        </>
      )}
      {heading} · <bdi>{waiting.age}</bdi>
    </>
  );
  const action: WaitingAction = {
    id: name,
    heading,
    actor: waiting.actor && (
      <span aria-hidden="true">
        <Agent
          name={waiting.actor}
          bareName={waiting.bareName}
          harness={waiting.harness}
        />
      </span>
    ),
    lead: subtitle,
    title,
    short: title,
    subtitle,
    openLabel: t("web.library.waiting.review"),
    actions: (
      <Button
        variant={waiting.group === "you" ? "primary" : "secondary"}
        size={phone ? "touch" : "lg"}
        data-opens-decision=""
        onClick={onOpen}
      >
        {phone
          ? t("web.library.waiting.reviewChanges")
          : t("web.library.waiting.review")}
      </Button>
    ),
  };
  return phone ? (
    <Dock
      action={action}
      className={styles.dock}
      variant="compact"
      quiet={waiting.group !== "you"}
      sheetVariant="anchored"
    />
  ) : (
    <WaitingCard action={action} variant="bar" />
  );
}
