import { Bot, Clock, Lock, Terminal, type LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import { Icon } from "../../icon";
import { Card } from "../card";
import { Tray, TrayHeader } from "../tray";
import { CodeBlock } from "./code-block";
import styles from "./code-block.examples.module.css";

const signInCommand = "lorebay login";
const joinPromptCommand =
  "lorebay space join-prompt customer-support-and-operations --org rowanfield-holdings-international-research-and-development";
// The run code in these specimens is fictional.
const runCode = "lb_run_9f2c4d81e7a03b56";
const longRunCode =
  "lb_run_9f2c4d81e7a03b56c9f2e1d07a4b6e3f58c2a9d1b7e40f6a3c8d5b2e9f1a7c4d0";

export function joinPrompt({ org, space }: { org: string; space: string }) {
  const code =
    space === "Ops & support"
      ? "ops-7KX2-QM"
      : "customer-support-operations-7KX2-QM";
  return [
    `Join ${org}'s ${space} space on Lorebay.`,
    `Join code: ${code}`,
    `Run: lorebay join ${code}`,
    `Then tell me "joined" and I'll start on ${space}'s goals.`,
  ].join("\n");
}

export function taskJson({
  key,
  state,
  meanwhile,
}: {
  key: string;
  state: string;
  meanwhile?: string;
}) {
  return `{
  "task": "${key}",
  "state": "${state}",
  "matched": 18,
  "of": 24${meanwhile ? `,\n  "now": "${meanwhile} while Elena decides on #4821, which is over the $500 refund cap"` : ""}
}`;
}

function Stage({ children }: { children: ReactNode }) {
  return <main className={styles.stage}>{children}</main>;
}

function CodeTray({
  children,
  icon,
  heading,
}: {
  children: ReactNode;
  icon: LucideIcon;
  heading: string;
}) {
  return (
    <Tray>
      <TrayHeader icon={icon} heading={<h2>{heading}</h2>} />
      <Card className={styles.card} size="tight">
        {children}
      </Card>
    </Tray>
  );
}

export function CommandExample({
  worst = false,
  disabled = false,
}: {
  worst?: boolean;
  disabled?: boolean;
}) {
  return (
    <Stage>
      <CodeTray icon={Terminal} heading="Sign in from your terminal">
        <CodeBlock
          variant="command"
          text={worst ? joinPromptCommand : signInCommand}
          copyDisabled={disabled}
        />
        <p className={styles.meta}>Opens your browser to finish signing in.</p>
      </CodeTray>
    </Stage>
  );
}

export function PromptExample({
  space,
  text,
}: {
  space: string;
  text: string;
}) {
  return (
    <Stage>
      <CodeTray icon={Bot} heading={`Bring an agent into ${space}`}>
        <CodeBlock
          variant="prompt"
          label="Join prompt"
          text={text}
          copyAccessibleLabel="Copy all of the join prompt"
        />
        <p className={styles.meta}>Paste it in your agent's chat.</p>
      </CodeTray>
    </Stage>
  );
}

export function ShownOnceExample({
  taskKey,
  text,
  worst = false,
}: {
  taskKey: string;
  text: string;
  worst?: boolean;
}) {
  return (
    <Stage>
      <CodeTray icon={Lock} heading="New run code">
        <p className={styles.lead}>
          Copy this code now. You won't see it again.
        </p>
        <CodeBlock variant="secret" text={worst ? longRunCode : runCode} />
        <p className={styles.meta}>
          <Icon icon={Clock} className={styles.clock} />
          Lapses in 24 h
        </p>
      </CodeTray>
      <section className={styles.json}>
        <p className={styles.caption}>
          JSON scrolls sideways instead of wrapping
        </p>
        <Card size="tight">
          <CodeBlock variant="json" label={`${taskKey} as JSON`} text={text} />
        </Card>
      </section>
    </Stage>
  );
}

export function PhonePromptExample({
  space,
  text,
  embedded = false,
}: {
  space: string;
  text: string;
  embedded?: boolean;
}) {
  const Frame = embedded ? "div" : "main";
  return (
    <Frame className={styles.phone} data-embedded={embedded || undefined}>
      <p>Paste this in your agent's chat. It brings the agent into {space}.</p>
      <CodeBlock
        variant="prompt"
        copyPlacement="below"
        copyLabel="Copy the join prompt"
        text={text}
      />
    </Frame>
  );
}
