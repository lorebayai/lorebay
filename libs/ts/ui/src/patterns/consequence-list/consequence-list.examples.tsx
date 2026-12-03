import type { ReactNode } from "react";
import { Card } from "../../primitives/card";
import { ConsequenceList, type ConsequenceRow } from ".";
import styles from "./consequence-list.stories.module.css";

export function ConsequenceExampleFrame({
  children,
  dialog,
}: {
  children: ReactNode;
  dialog?: boolean;
}) {
  return (
    <div className={styles.stage} data-context={dialog ? "dialog" : undefined}>
      <Card size="tight">{children}</Card>
    </div>
  );
}

export function ConsequenceNumber({ children }: { children: ReactNode }) {
  return <span className={styles.number}>{children}</span>;
}

export function MemberRemovalExample({
  className,
  goalRecipient,
  requestRecipient,
  requests,
}: {
  className?: string;
  goalRecipient?: ReactNode;
  requestRecipient?: ReactNode;
  requests: readonly { id: string; q: string }[];
}) {
  const rows: ConsequenceRow[] = [
    {
      id: "access",
      label: "Now",
      content: "Miles loses access now. What he made stays, marked as his.",
    },
    {
      id: "goal",
      label: "Passes",
      content: (
        <>
          Goal he owns: <ConsequenceNumber>G-2</ConsequenceNumber> Support
          replies{" "}
          <span className={styles.handoff}>
            → passes to{goalRecipient ?? " you"}
          </span>
        </>
      ),
    },
    {
      id: "requests",
      label: "Passes",
      content: (
        <>
          Waiting on Miles:{" "}
          <ConsequenceNumber>{requests.length}</ConsequenceNumber> requests{" "}
          <span className={styles.handoff}>
            → pass to{requestRecipient ?? " you"}
          </span>
          <ul className={styles.requests} role="list">
            {requests.map(({ id, q }) => (
              <li key={id}>{q}</li>
            ))}
          </ul>
        </>
      ),
    },
  ];

  return <ConsequenceList className={className} rows={rows} />;
}

export const memberRemovalRequests = [
  { id: "partners", q: "Which customers go first?" },
  { id: "support", q: "Review the new support macros" },
];

export const rowanfieldDeletionCounts = [
  {
    id: "spaces",
    content: (
      <>
        <ConsequenceNumber>4</ConsequenceNumber> spaces,{" "}
        <ConsequenceNumber>1</ConsequenceNumber> archived
      </>
    ),
  },
  {
    id: "goals",
    content: (
      <>
        <ConsequenceNumber>6</ConsequenceNumber> goals
      </>
    ),
  },
  {
    id: "tasks",
    content: (
      <>
        <ConsequenceNumber>13</ConsequenceNumber> tasks
      </>
    ),
  },
  {
    id: "knowledge",
    content: (
      <>
        <ConsequenceNumber>14</ConsequenceNumber> Knowledge entries
      </>
    ),
  },
  {
    id: "members",
    content: (
      <>
        <ConsequenceNumber>18</ConsequenceNumber> members lose access
      </>
    ),
  },
  {
    id: "agents",
    content: (
      <>
        <ConsequenceNumber>4</ConsequenceNumber> agents are disconnected
      </>
    ),
  },
];

export const rowanfieldRetainedRecords = [
  {
    id: "files",
    label: "Files",
    content: "Stay in the space, readable by its members",
  },
  {
    id: "audit",
    label: "Stays",
    content: (
      <>
        The audit record, <ConsequenceNumber>400</ConsequenceNumber> days
      </>
    ),
  },
];
