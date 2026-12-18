import { Button } from "@lorebay/ui/button";
import { CopyButton } from "@lorebay/ui/copy-button";
import { coverColors } from "@lorebay/ui/cover";
import { Icon } from "@lorebay/ui/icon";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { FileText } from "lucide-react";
import { useState, type ReactNode } from "react";
import { filled } from "../../../../slots";
import { mostRead, type Entry, type Folder } from "./model";
import styles from "./knowledge-view.module.css";

export function ReadMost({
  entries,
  hue,
  onEntry,
}: {
  entries: readonly Entry[];
  hue: Folder["hue"];
  onEntry: (id: string) => void;
}) {
  const top = mostRead(entries);
  const max = top[0]?.count;
  if (!max) return null;
  return (
    <section
      className={[styles.most, coverColors(hue)].join(" ")}
      aria-label="Agents read most, last 14 days"
    >
      <h3>Agents read most, last 14 days</h3>
      <ul>
        {top.map(({ entry, count }) => (
          <li key={entry.id}>
            <button
              type="button"
              onClick={() => {
                onEntry(entry.id);
              }}
            >
              <span>{entry.name}</span>
              <i
                aria-hidden="true"
                style={{ inlineSize: `${String((count / max) * 100)}%` }}
              />
              <small>{count}</small>
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}

export function RulesLimit({
  count,
  percent,
  attempt,
  setBy,
  phone,
  end,
}: {
  count: number;
  percent?: number;
  attempt?: { required: number; remaining: number };
  setBy: string;
  phone?: boolean;
  end?: ReactNode;
}) {
  return (
    <div className={styles.limit} data-phone={phone || undefined}>
      <p>
        {count} {count === 1 ? "Rule" : "Rules"}
        {percent !== undefined && ` · ${String(percent)}% of the Rules limit`} ·
        set by {setBy}
        {filled(end) && " "}
        {end}
      </p>
      <p>
        Agents read these first. Lorebay can’t force an agent to follow them.
      </p>
      {attempt ? (
        <p>
          This change needs {String(attempt.required)}% of the Rules limit.{" "}
          {String(attempt.remaining)}% is left.
        </p>
      ) : percent !== undefined && percent >= 100 ? (
        <p>At the limit, you can’t add more Rules.</p>
      ) : percent !== undefined && percent >= 80 ? (
        <p>You’re near the Rules limit.</p>
      ) : null}
    </div>
  );
}

export function EmptyCopy({
  phone,
  prompt,
  connect,
}: {
  phone: boolean;
  prompt?: string;
  connect?: { label: string; onOpen: () => void };
}) {
  return (
    <section className={styles.emptyCopy} data-phone={phone || undefined}>
      <h3>No entries yet</h3>
      {connect ? (
        <Button
          variant="primary"
          size={phone ? "touch" : "lg"}
          onClick={connect.onOpen}
        >
          {connect.label}
        </Button>
      ) : (
        prompt && (
          <>
            <p>Ask your agent to bring in the first entry.</p>
            <KnowledgePromptCopy key={prompt} prompt={prompt} phone={phone} />
          </>
        )
      )}
    </section>
  );
}

function KnowledgePromptCopy({
  prompt,
  phone,
}: {
  prompt: string;
  phone: boolean;
}) {
  const [manualPrompt, setManualPrompt] = useState<string>();
  return (
    <>
      <CopyButton
        variant="primary"
        size={phone ? "touch" : "lg"}
        text={prompt}
        label="Copy prompt"
        onResult={(result) => {
          setManualPrompt(result === "failed" ? prompt : undefined);
        }}
      />
      {manualPrompt !== undefined && (
        <ManualCopy value={manualPrompt} label="Knowledge prompt" />
      )}
    </>
  );
}

export function ExampleRow() {
  return (
    <li className={styles.exampleRow}>
      <Icon icon={FileText} />
      <span>
        <span className={styles.exampleLabel}>Example</span>
        <strong>Working in this space</strong>
        <small>How team workflows and responsibilities are organized.</small>
      </span>
    </li>
  );
}
