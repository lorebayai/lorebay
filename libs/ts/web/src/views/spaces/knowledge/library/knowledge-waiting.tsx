import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { Icon } from "@lorebay/ui/icon";
import { Agent } from "@lorebay/ui/space-list";
import { ChevronRight } from "lucide-react";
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
  const mine = waiting.group === "you";
  const title = mine
    ? t("web.library.waiting.changesWaitingOnYou", { count: waiting.count })
    : waiting.waitsOn
      ? t.rich("web.library.waiting.waitingOnOther", {
          name: waiting.waitsOn,
          person: (name) => <bdi>{name}</bdi>,
        })
      : t("web.library.waiting.changesWaiting", { count: waiting.count });
  const actor = waiting.actor && (
    <Agent
      name={waiting.actor}
      bareName={waiting.bareName}
      harness={waiting.harness}
    />
  );
  return phone ? (
    <Button
      className={styles.phoneWait}
      variant="secondary"
      size="touch"
      onClick={onOpen}
    >
      <span className={styles.waitCaption}>
        {actor}
        <span>{title}</span>
        <Icon icon={ChevronRight} />
      </span>
    </Button>
  ) : (
    <div className={styles.waitLine}>
      {actor}
      <p>{title}</p>
      <Button variant={mine ? "primary" : "secondary"} onClick={onOpen}>
        {t("web.library.waiting.review")}
      </Button>
    </div>
  );
}
