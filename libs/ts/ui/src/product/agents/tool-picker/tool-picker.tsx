"use client";

import { Radio, RadioGroup } from "@ui-sdk/react/radio";
import {
  Check,
  ChevronDown,
  Copy,
  MessageSquare,
  Plug,
  SquareTerminal,
} from "lucide-react";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { Icon } from "../../../icon";
import {
  Accordion,
  AccordionHeader,
  AccordionItem,
  AccordionPanel,
  AccordionTrigger,
} from "../../../primitives/accordion";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import { Link } from "../../../primitives/link";
import { PopoverContent, PopoverTitle } from "../../../primitives/popover";
import { cx } from "../../../styles/cx";
import { HarnessLogo } from "../harness-logo";
import styles from "./tool-picker.module.css";

const chatTools = ["claude-app", "chatgpt"] as const;
const codingTools = [
  "claude-code",
  "codex",
  "cursor",
  "copilot-cli",
  "gemini-cli",
] as const;
const otherTools = ["other"] as const;

type CodingToolId = (typeof codingTools)[number];
export type ToolId = (typeof chatTools)[number] | CodingToolId | "other";

const tools = {
  "claude-app": { name: "Claude app", preview: "chat" },
  chatgpt: { name: "ChatGPT", preview: "chat" },
  "claude-code": { name: "Claude Code", preview: "terminal" },
  codex: { name: "Codex", preview: "terminal" },
  cursor: { name: "Cursor", preview: "editor" },
  "copilot-cli": { name: "Copilot CLI", preview: "terminal" },
  "gemini-cli": { name: "Gemini CLI", preview: "terminal" },
  other: { name: "Other compatible tool", preview: "other" },
} as const;

const groups = [
  { label: "Chat app", icon: MessageSquare, ids: chatTools },
  { label: "Coding tool", icon: SquareTerminal, ids: codingTools },
  { label: "Other", icon: Plug, ids: otherTools },
] as const;

const initialTools: readonly ToolId[] = ["claude-app", "claude-code", "codex"];
const allTools = groups.flatMap(({ ids }) => [...ids]);

function availableGroups(available: readonly ToolId[]) {
  return groups
    .map(({ ids, ...group }) => ({
      ...group,
      ids: ids.filter((id: ToolId) => available.includes(id)),
    }))
    .filter(({ ids }) => ids.length > 0);
}

function ToolName({ id, brand }: { id: ToolId; brand?: boolean }) {
  return (
    <span className={styles.toolName}>
      {id === "other" ? (
        <>
          <Icon icon={Plug} />
          <span>{tools[id].name}</span>
        </>
      ) : (
        <HarnessLogo
          harness={id}
          presentation="named"
          variant={brand ? "brand" : "monochrome"}
          size="header"
        />
      )}
    </span>
  );
}

function ToolPreview({ id }: { id: ToolId }) {
  const { preview } = tools[id];
  if (preview === "other") {
    return (
      <span
        className={styles.preview}
        data-preview={preview}
        aria-hidden="true"
      >
        <Icon icon={Plug} className={styles.previewIcon} />
      </span>
    );
  }

  return (
    <span className={styles.preview} data-preview={preview} aria-hidden="true">
      <span className={styles.previewBar}>
        <i />
        <i />
        <i />
      </span>
      <span className={styles.previewBody}>
        {preview === "chat" && (
          <>
            <i className={styles.reply} />
            <i className={styles.message} />
            <i className={styles.compose} />
          </>
        )}
        {preview === "terminal" && (
          <span className={styles.terminalPrompt}>
            $<i />
            <b />
          </span>
        )}
        {preview === "editor" && (
          <>
            <i className={styles.editorSidebar} />
            <span className={styles.editorCode}>
              <i />
              <i />
              <i />
              <i />
            </span>
          </>
        )}
      </span>
    </span>
  );
}

function nextStep(id: ToolId | null) {
  if (!id) return "Pick the one you use. You can connect another later.";
  const { name, preview } = tools[id];
  if (preview === "chat") return `Next: two pictures of ${name}'s settings.`;
  if (preview === "other")
    return "Next: Lorebay's address for agents, and how it signs in.";
  return `Next: one command for ${name}.`;
}

export interface ToolPickerProps {
  /** `step` is the compact list drawn as a setup's first step, without its Card. */
  variant?: "cards" | "compact" | "step" | "phone";
  available?: readonly ToolId[];
  value?: ToolId | null;
  defaultValue?: ToolId | null;
  onValueChange?: (value: ToolId | null) => void;
  lastPicked?: ToolId;
  connected?: readonly ToolId[];
  disabled?: boolean;
  disabledTools?: readonly ToolId[];
  /** The compact join prompt's trigger for Connect a tool. */
  connectAction?: ReactNode;
}

export function ToolPicker({
  variant = "cards",
  available = variant === "cards" ? initialTools : allTools,
  value,
  defaultValue = null,
  onValueChange,
  lastPicked,
  connected = [],
  disabled,
  disabledTools = [],
  connectAction,
}: ToolPickerProps) {
  const headingId = useId();
  const [selected, setSelected] = useState(defaultValue);
  const requested = value === undefined ? selected : value;
  const current = requested && available.includes(requested) ? requested : null;
  const options = availableGroups(available);

  function choose(next: ToolId | null) {
    if (value === undefined) setSelected(next);
    onValueChange?.(next);
  }

  const content = (
    <>
      <div className={styles.heading}>
        <span className={styles.step} aria-hidden="true">
          1
        </span>
        <h2 id={headingId}>Connect your tool</h2>
        {variant !== "cards" && variant !== "phone" && connectAction && (
          <div className={styles.connectAction}>{connectAction}</div>
        )}
      </div>
      {variant === "phone" ? (
        <div className={styles.selectWrap}>
          <select
            aria-label="Your tool"
            className={styles.select}
            value={current ?? ""}
            onChange={(event) => {
              choose(event.target.value as ToolId);
            }}
            disabled={disabled || options.length === 0}
          >
            <option value="" disabled>
              Choose your tool
            </option>
            {options.map(({ label, ids }) => (
              <optgroup label={label} key={label}>
                {ids.map((id) => (
                  <option
                    value={id}
                    key={id}
                    disabled={disabledTools.includes(id)}
                  >
                    {tools[id].name}
                  </option>
                ))}
              </optgroup>
            ))}
          </select>
          <Icon icon={ChevronDown} className={styles.selectIcon} />
        </div>
      ) : (
        <RadioGroup<ToolId>
          className={styles.groups}
          aria-labelledby={headingId}
          value={current}
          disabled={disabled}
          onValueChange={choose}
        >
          {options.map(({ label, icon, ids }) => (
            <div
              className={styles.group}
              key={label}
              role="group"
              aria-label={label}
            >
              <p className={styles.groupLabel} aria-hidden="true">
                {variant === "compact" && label !== "Other" && (
                  <Icon icon={icon} />
                )}
                {variant === "cards" || label !== "Other" ? label : null}
              </p>
              <div className={styles.choices}>
                {ids.map((id) => (
                  <ToolRadio
                    key={id}
                    id={id}
                    card={variant === "cards"}
                    brand={variant !== "compact"}
                    disabled={disabledTools.includes(id)}
                    connected={connected.includes(id)}
                    lastPicked={lastPicked === id}
                  />
                ))}
              </div>
            </div>
          ))}
        </RadioGroup>
      )}
      {variant !== "step" && (
        <p className={styles.hint} aria-live="polite">
          {nextStep(current)}
        </p>
      )}
    </>
  );

  return variant === "phone" || variant === "step" ? (
    <div className={styles.picker} data-variant={variant}>
      {content}
    </div>
  ) : (
    <Card className={styles.picker} data-variant={variant}>
      {content}
    </Card>
  );
}

function ToolRadio({
  id,
  card,
  brand,
  disabled,
  connected,
  lastPicked,
}: {
  id: ToolId;
  card: boolean;
  brand: boolean;
  disabled: boolean;
  connected: boolean;
  lastPicked: boolean;
}) {
  const noteId = useId();
  const note = card && (connected || lastPicked);
  return (
    <Radio
      className={styles.radio}
      value={id}
      disabled={disabled}
      aria-label={tools[id].name}
      aria-describedby={note ? noteId : undefined}
    >
      {card && <ToolPreview id={id} />}
      <span className={styles.dot} aria-hidden="true" />
      <ToolName id={id} brand={brand} />
      {note && (
        <span className={styles.note} id={noteId}>
          {connected ? (
            <>
              <Icon icon={Check} />
              connected
            </>
          ) : (
            "your last pick"
          )}
        </span>
      )}
    </Radio>
  );
}

export interface ToolConnectionPopoverProps {
  className?: string;
  organization: string;
  agentAddress: string;
  /** Commands are supplied by the caller for the current server. */
  commands: Partial<Record<CodingToolId, string>>;
  available?: readonly ToolId[];
  initialTool?: ToolId;
  disabledTools?: readonly ToolId[];
  skillHref?: string;
  signInHref?: string;
  pluginCommandsHref?: string;
  /** Server controls supplied by the screen that owns the connection. */
  advanced?: ReactNode;
}

export function ToolConnectionPopover({
  className,
  organization,
  available = allTools,
  initialTool,
  disabledTools = [],
  advanced,
  ...details
}: ToolConnectionPopoverProps) {
  return (
    <PopoverContent className={cx(styles.connection, className)}>
      <PopoverTitle className={styles.connectionTitle}>
        Connect a tool to {organization}
      </PopoverTitle>
      <Accordion
        className={styles.connectionList}
        defaultValue={
          initialTool &&
          available.includes(initialTool) &&
          !disabledTools.includes(initialTool)
            ? [initialTool]
            : []
        }
      >
        {availableGroups(available).map(({ label, icon, ids }) => (
          <div className={styles.connectionGroup} key={label}>
            {label !== "Other" && (
              <p className={styles.connectionLabel}>
                <Icon icon={icon} />
                {label}
              </p>
            )}
            {ids.map((id) => (
              <AccordionItem
                key={id}
                value={id}
                className={styles.connectionItem}
                disabled={disabledTools.includes(id)}
              >
                <AccordionHeader>
                  <AccordionTrigger className={styles.connectionTrigger}>
                    <ToolName id={id} />
                  </AccordionTrigger>
                </AccordionHeader>
                <AccordionPanel
                  className={styles.connectionPanel}
                  render={(props, state) => (
                    <div {...props} inert={!state.open} />
                  )}
                >
                  <div className={styles.connectionDetails}>
                    <ConnectionDetails
                      key={details.agentAddress}
                      id={id}
                      organization={organization}
                      {...details}
                    />
                  </div>
                </AccordionPanel>
              </AccordionItem>
            ))}
          </div>
        ))}
      </Accordion>
      <p className={styles.connectionFooter}>
        Each step connects to {organization} only. Another organization needs
        its own.
      </p>
      {advanced && (
        <Accordion>
          <AccordionItem value="server" className={styles.connectionItem}>
            <AccordionHeader>
              <AccordionTrigger className={styles.advancedTrigger}>
                Advanced: use another server
              </AccordionTrigger>
            </AccordionHeader>
            <AccordionPanel
              className={styles.connectionPanel}
              render={(props, state) => <div {...props} inert={!state.open} />}
            >
              <div className={styles.connectionDetails}>{advanced}</div>
            </AccordionPanel>
          </AccordionItem>
        </Accordion>
      )}
    </PopoverContent>
  );
}

function ConnectionDetails({
  id,
  organization,
  agentAddress,
  commands,
  skillHref,
  signInHref,
  pluginCommandsHref,
}: Pick<
  ToolConnectionPopoverProps,
  | "organization"
  | "agentAddress"
  | "commands"
  | "skillHref"
  | "signInHref"
  | "pluginCommandsHref"
> & { id: ToolId }) {
  const skill = skillHref && (
    <Link className={styles.textAction} href={skillHref}>
      Lorebay's skill ›
    </Link>
  );
  if (id === "claude-app" || id === "chatgpt") {
    return (
      <>
        <p>
          In {tools[id].name}'s settings, add a custom connector with this name
          and address.
        </p>
        <CopyField label="connector name" value={`Lorebay · ${organization}`} />
        <CopyField label="address for agents" value={agentAddress} />
        {skill}
      </>
    );
  }
  if (id === "other") {
    return (
      <>
        <p>Lorebay's address for agents:</p>
        <CopyField label="address for agents" value={agentAddress} />
        <div className={styles.detailsLinks}>
          {skill}
          {signInHref && (
            <Link className={styles.textAction} href={signInHref}>
              How it signs in ›
            </Link>
          )}
        </div>
        <p className={styles.connectionStatus}>Not connected yet</p>
      </>
    );
  }

  const plugin = id === "claude-code" || id === "codex";
  return (
    <>
      <div className={styles.command}>
        <CopyButton value={commands[id]} command />
        <span>
          {plugin
            ? "installs Lorebay's plugin"
            : "adds Lorebay's address for agents"}
        </span>
      </div>
      {plugin && pluginCommandsHref && (
        <Link className={styles.textAction} href={pluginCommandsHref}>
          Plugin commands ›
        </Link>
      )}
    </>
  );
}

function CopyField({ value, label }: { value: string; label: string }) {
  return (
    <div className={styles.copyField}>
      <code>{value}</code>
      <CopyButton label={label} value={value} />
    </div>
  );
}

function CopyButton({
  value,
  label,
  command,
}: {
  value?: string;
  label?: string;
  command?: boolean;
}) {
  const [feedback, setFeedback] = useState<"success" | "error">();
  const manual = useRef<HTMLElement>(null);
  const showManual = command && feedback === "error";
  useEffect(() => {
    const block = manual.current;
    if (!block) return;
    block.focus({ preventScroll: true });
    window.getSelection()?.selectAllChildren(block);
  }, [showManual]);
  useEffect(() => {
    if (feedback !== "success") return;
    const timeout = window.setTimeout(() => {
      setFeedback(undefined);
    }, 1600);
    return () => {
      window.clearTimeout(timeout);
    };
  }, [feedback]);
  async function copy() {
    if (!value) return;
    setFeedback(undefined);
    try {
      await navigator.clipboard.writeText(value);
      setFeedback("success");
    } catch {
      setFeedback("error");
    }
  }

  return (
    <>
      <Button
        type="button"
        size={command ? "md" : "sm"}
        leadingIcon={command ? Copy : undefined}
        aria-label={label ? `Copy ${label}` : undefined}
        disabled={!value}
        successLabel="Copied"
        successful={feedback === "success"}
        onClick={() => {
          void copy();
        }}
      >
        {command ? "Copy the command" : "Copy"}
      </Button>
      <span
        className={styles.copyFeedback}
        data-error={feedback === "error" ? "" : undefined}
        role="status"
      >
        {feedback === "success"
          ? "Copied"
          : feedback === "error"
            ? "Could not copy"
            : ""}
      </span>
      {showManual && (
        <code
          ref={manual}
          className={styles.manualCommand}
          tabIndex={0}
          aria-label="Command to copy by hand"
        >
          {value}
        </code>
      )}
    </>
  );
}
