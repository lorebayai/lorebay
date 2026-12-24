import { Button } from "@lorebay/ui/button";
import { Dock } from "@lorebay/ui/dock";
import { Agent } from "@lorebay/ui/space-list";
import { WaitingCard, type WaitingAction } from "@lorebay/ui/waiting-card";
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
  const title = waiting.title;
  const subtitle = `Waiting on you · ${waiting.age}`;
  const action: WaitingAction = {
    id: waiting.title,
    heading: "Waiting on you",
    actor: (
      <span aria-hidden="true">
        <Agent name={waiting.actor} harness={waiting.harness} />
      </span>
    ),
    lead: subtitle,
    title,
    short: title,
    subtitle,
    openLabel: "Review",
    actions: (
      <Button
        variant="primary"
        size={phone ? "touch" : "lg"}
        data-opens-decision=""
        onClick={onOpen}
      >
        {phone ? "Review changes" : "Review"}
      </Button>
    ),
  };
  return phone ? (
    <Dock
      action={action}
      className={styles.dock}
      variant="compact"
      sheetVariant="anchored"
    />
  ) : (
    <WaitingCard action={action} variant="bar" />
  );
}
