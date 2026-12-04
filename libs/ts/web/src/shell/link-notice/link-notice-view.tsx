import { CodeBlock } from "@lorebay/ui/code-block";
import { Icon } from "@lorebay/ui/icon";
import { ObjectRefHeader } from "@lorebay/ui/object-ref";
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
import { quoteCliArgument } from "../../tables/request-commands";
import styles from "./link-notice-view.module.css";

const kinds = {
  space: { label: "Space", icon: Layers },
  goal: { label: "Goal", icon: Target },
  task: { label: "Task", icon: ListChecks },
  request: { label: "Request", icon: MessageSquare },
  knowledge: { label: "Knowledge", icon: BookOpen },
  file: { label: "File", icon: File },
  suggestion: { label: "Suggestion", icon: Sparkles },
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

const notice = "This server's web doesn't show this page.";

/** Shows the readable identity and CLI access for a page whose surface is off. */
export function LinkNoticeView({
  object,
  address,
  decide,
  frame,
}: LinkNoticeViewProps) {
  const Container = frame === "standalone" ? "main" : "section";
  const kind = object && kinds[object.kind];
  const title = object?.title;
  const readName = object?.kind === "space" ? object.title : object?.key;

  return (
    <Container className={styles.notice} data-frame={frame}>
      <PageHeader
        variant={object ? "list" : undefined}
        title={
          object ? (
            <ObjectRefHeader
              className={styles.object}
              render={<span />}
              objectKey={title === undefined ? undefined : object.key}
              title={title === undefined ? object.key : ` · ${title}`}
            />
          ) : (
            "This address"
          )
        }
        metadata={
          object &&
          kind && (
            <span className={styles.context}>
              <Icon icon={kind.icon} size="sm" />
              {kind.label}
              {object.space && ` · ${object.space}`}
            </span>
          )
        }
      />
      <div className={styles.actions}>
        <p>
          {notice}
          {readName !== undefined &&
            ` Ask your agent to read ${readName}, or run:`}
        </p>
        {object && (
          <CodeBlock
            variant="command"
            text={`lorebay open ${quoteCliArgument(address)}`}
          />
        )}
        {object?.kind === "request" && decide && decide.commands.length > 0 && (
          <div className={styles.decisions}>
            {decide.verb && <p>To {decide.verb} it, run:</p>}
            {decide.commands.map((command, index) => (
              <CodeBlock variant="command" text={command} key={index} />
            ))}
          </div>
        )}
      </div>
    </Container>
  );
}
