"use client";

import { CapabilityLine } from "@lorebay/ui/capability-line";
import { CodeBlock } from "@lorebay/ui/code-block";
import { Icon } from "@lorebay/ui/icon";
import { ManualCopyHint } from "@lorebay/ui/manual-copy";
import { PageHeader } from "@lorebay/ui/page-header";
import {
  BookOpen,
  File,
  Layers,
  ListChecks,
  MessageSquare,
  Sparkles,
  Target,
} from "lucide-react";
import { useState, type Dispatch, type SetStateAction } from "react";
import { quoteCliArgument } from "../../tables/request-commands";
import styles from "./link-notice-view.module.css";

const kinds = {
  space: { label: "A space", icon: Layers },
  goal: { label: "A goal", icon: Target },
  task: { label: "A task", icon: ListChecks },
  request: { label: "A request", icon: MessageSquare },
  knowledge: { label: "A Knowledge entry", icon: BookOpen },
  file: { label: "A file", icon: File },
  suggestion: { label: "A suggestion", icon: Sparkles },
};

type NoticeObject = { key: string; space?: string } & (
  | { kind: Exclude<keyof typeof kinds, "suggestion">; title: string }
  | { kind: "suggestion"; title?: string }
);

export type LinkNoticeViewProps = {
  object?: NoticeObject;
  address: string;
  decide?: { verb?: string; commands: readonly string[] };
  frame: "shell" | "standalone";
};

function NoticeCommand({
  command,
  refused,
  setRefused,
}: {
  command: string;
  refused: symbol | undefined;
  setRefused: Dispatch<SetStateAction<symbol | undefined>>;
}) {
  // A restored command mounts with an idle button and needs its own hint identity.
  const [occurrence] = useState(() => Symbol());

  return (
    <div className={styles.command}>
      <CodeBlock
        variant="command"
        text={command}
        onCopyResult={(result) => {
          if (result === "failed") {
            setRefused(occurrence);
          } else {
            setRefused((current) =>
              current === occurrence ? undefined : current,
            );
          }
        }}
      />
      {refused === occurrence && <ManualCopyHint />}
    </div>
  );
}

/** Shows the readable identity and CLI access for a page whose surface is off. */
export function LinkNoticeView({
  object,
  address,
  decide,
  frame,
}: LinkNoticeViewProps) {
  const [refused, setRefused] = useState<symbol>();
  const Container = frame === "standalone" ? "main" : "section";
  const kind = object && kinds[object.kind];
  const keyed = object?.title !== undefined && object.kind !== "space";
  const verb = decide?.verb?.trim() || "decide";
  const groups: {
    id: "read" | "decide";
    sentence: string;
    commands: readonly string[];
  }[] = [];
  if (object) {
    groups.push({
      id: "read",
      sentence: "Read it through your agent, or with the Lorebay CLI:",
      commands: [`lorebay open ${quoteCliArgument(address)}`],
    });
  }
  if (object?.kind === "request" && decide && decide.commands.length > 0) {
    groups.push({
      id: "decide",
      sentence: `${verb.charAt(0).toUpperCase()}${verb.slice(1)} it with the Lorebay CLI:`,
      commands: decide.commands,
    });
  }

  return (
    <Container className={styles.notice} data-frame={frame}>
      <PageHeader
        variant="record"
        recordKey={keyed ? object.key : undefined}
        title={object ? (object.title ?? object.key) : "This address"}
        metadataLeading={
          kind && (
            <Icon icon={kind.icon} size="sm" className={styles.kindIcon} />
          )
        }
        metadata={
          kind &&
          (object.space ? `${kind.label} in ${object.space}` : kind.label)
        }
      />
      <CapabilityLine cause="unsupported">
        This server's web doesn't show this page.
      </CapabilityLine>
      {groups.map(({ id, sentence, commands }) => (
        <div className={styles.group} key={id}>
          <p>{sentence}</p>
          {commands.map((command, index) => (
            <NoticeCommand
              key={`${id}:${String(index)}:${command}`}
              command={command}
              refused={refused}
              setRefused={setRefused}
            />
          ))}
        </div>
      ))}
    </Container>
  );
}
