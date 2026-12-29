import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { Icon } from "@lorebay/ui/icon";
import { Link } from "@lorebay/ui/link";
import { Agent } from "@lorebay/ui/space-list";
import { ChevronRight } from "lucide-react";
import { followRouteLink } from "../../../../shell/route-navigation";
import type { Waiting } from "./model";
import styles from "./knowledge-view.module.css";

export function KnowledgeWaiting({
  waiting,
  phone,
  href,
  onOpen,
}: {
  waiting: Waiting;
  phone: boolean;
  href: string;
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
    <Link
      className={styles.phoneWait}
      href={href}
      onClick={(event) => {
        followRouteLink(event, href, onOpen);
      }}
    >
      <span className={styles.waitCaption}>
        {actor && <span className={styles.waitActor}>{actor}</span>}
        <span>{title}</span>
        <Icon icon={ChevronRight} />
      </span>
    </Link>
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
