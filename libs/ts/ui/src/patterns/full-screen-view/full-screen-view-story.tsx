import { X } from "lucide-react";
import { type ReactNode, useLayoutEffect, useRef, useState } from "react";
import { Seal } from "../../brand/seal";
import { Icon } from "../../icon";
import { Button } from "../../primitives/button";
import { IconButton } from "../../primitives/icon-button";
import { ConsequenceList } from "../consequence-list";
import { FullScreenView } from "./full-screen-view";
import styles from "./full-screen-view-stories.module.css";

const reconnect =
  "To bring Harbor back, reconnect its tool, then paste a join prompt into its chat.";

const approvalFacts = {
  pay: "Tidewater Print · $1,240.00 · invoice INV-2291 · October",
  threshold: "payments over $1,000 need Elena's approval",
  quote:
    "“Pay Tidewater Print $1,240 for October? It matches the purchase order.”",
  blocks: "Vendor payments' October payments",
};

function Facts({
  rows,
  className,
}: {
  rows: readonly (readonly [string, ReactNode])[];
  className?: string;
}) {
  return (
    <dl className={className}>
      {rows.map(([label, value]) => (
        <div key={label}>
          <dt>{label}</dt>
          <dd>{value}</dd>
        </div>
      ))}
    </dl>
  );
}

function ApprovalFacts({
  harness,
  mark,
}: {
  harness?: ReactNode;
  mark: ReactNode;
}) {
  return (
    <Facts
      className={styles.facts}
      rows={[
        ["Pay", approvalFacts.pay],
        ["Ask before", approvalFacts.threshold],
        [
          "Asked by",
          <span className={styles.askedBy}>
            Scout {harness} for Dana · 2 h ago
          </span>,
        ],
        [
          "Scout says",
          <blockquote className={styles.quote}>
            {mark}
            <p>{approvalFacts.quote}</p>
          </blockquote>,
        ],
        ["Holds up", approvalFacts.blocks],
      ]}
    />
  );
}

function DisconnectFacts() {
  return (
    <>
      <h2 className={styles.question}>Disconnect Harbor from Rowanfield?</h2>
      <p className={styles.lead}>
        T‑19 Crew FAQ and emails is ready for review. Harbor is still working on
        T‑47 Interview follow-up emails in Customer research.
      </p>
      <ConsequenceList
        className={styles.effects}
        role="group"
        aria-label="What happens"
        rows={[
          {
            id: "goals",
            label: "Goals",
            content: (
              <>
                <b>2</b> lose their agent: Crew launch and Crew launch webinar
              </>
            ),
          },
          {
            id: "open-tasks",
            label: "Open tasks",
            content: (
              <>
                <b>4</b> canceled: T-22, T-41, T-47, T-48 · "disconnected by
                Elena"
              </>
            ),
          },
          {
            id: "planned",
            label: "Planned",
            content: (
              <>
                <b>1</b> task returned for another agent: T-49
              </>
            ),
          },
          {
            id: "requests",
            label: "Requests",
            content: (
              <>
                <b>4</b> withdrawn: 2 waiting on you, 2 on others
              </>
            ),
          },
          {
            id: "stays",
            label: "Stays",
            content: "Its work, marked as Harbor's",
          },
        ]}
      />
      <p className={styles.lead}>{reconnect}</p>
    </>
  );
}

type PreviewProps = {
  context?: "approval" | "disconnect";
  initialDone?: boolean;
  harness?: ReactNode;
  mark: ReactNode;
};

export function FullScreenViewPreview({
  context = "approval",
  initialDone = false,
  harness,
  mark,
}: PreviewProps) {
  const [done, setDone] = useState(initialDone);
  const [status, setStatus] = useState("");
  const statusFrame = useRef<number | undefined>(undefined);
  const outcome = useRef<HTMLHeadingElement>(null);
  const approval = context === "approval";

  useLayoutEffect(() => {
    if (done && !initialDone) outcome.current?.focus();
    return () => {
      if (statusFrame.current !== undefined) {
        cancelAnimationFrame(statusFrame.current);
        statusFrame.current = undefined;
      }
    };
  }, [done, initialDone]);

  function announce(message: string) {
    if (statusFrame.current !== undefined) {
      cancelAnimationFrame(statusFrame.current);
    }
    setStatus("");
    // Give the empty live region a paint so an identical cue can be announced again.
    statusFrame.current = requestAnimationFrame(() => {
      statusFrame.current = requestAnimationFrame(() => {
        statusFrame.current = undefined;
        setStatus(message);
      });
    });
  }

  function complete() {
    setStatus("");
    setDone(true);
  }

  const actions = approval ? (
    <>
      <Button
        onClick={() => {
          announce("Decline asks for a reason next");
        }}
      >
        Decline…
      </Button>
      <Button variant="primary" onClick={complete}>
        Approve $1,240.00
      </Button>
    </>
  ) : (
    <>
      <Button
        variant="ghost"
        onClick={() => {
          announce("Harbor stays connected");
        }}
      >
        Keep Harbor
      </Button>
      <Button variant="danger" onClick={complete}>
        Disconnect Harbor now
      </Button>
    </>
  );

  return (
    <FullScreenView
      className={styles.preview}
      title={approval ? "Approval · Ops & support" : "Disconnect Harbor"}
      closeAction={
        <IconButton icon={X} label="Close">
          <Icon icon={X} size="md" />
        </IconButton>
      }
      actions={done ? undefined : actions}
      actionLayout={approval ? "paired" : "stack"}
      status={status}
    >
      {done ? (
        <div className={styles.done}>
          <Seal pose="approved" size="moment" />
          <h2 ref={outcome} tabIndex={-1}>
            {approval
              ? "Approved · Scout pays Tidewater Print $1,240.00"
              : "Harbor is disconnected"}
          </h2>
          <p>
            {approval
              ? "Scout carries on with the payment."
              : `Its work stays, marked as Harbor's. ${reconnect}`}
          </p>
        </div>
      ) : approval ? (
        <ApprovalFacts harness={harness} mark={mark} />
      ) : (
        <DisconnectFacts />
      )}
    </FullScreenView>
  );
}
