"use client";

import type { Translate } from "../../../../messages";
import { useTranslations } from "#translator";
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
import { CopyButton as ValueCopyButton } from "../../../primitives/copy-button";
import { Link } from "../../../primitives/link";
import { PopoverContent, PopoverTitle } from "../../../primitives/popover";
import { cx } from "../../../styles/cx";
import { ManualCopy } from "../../shared/manual-copy";
import { HarnessLogo } from "../harness-logo";
import styles from "./tool-picker.module.css";

const chatTools = ["claude-app"] as const;
const codingTools = [
  "claude-code",
  "codex",
  "cursor",
  "copilot-cli",
  "gemini-cli",
  "antigravity",
] as const;
const otherTools = ["other"] as const;

type CodingToolId = (typeof codingTools)[number];
export type ToolId = (typeof chatTools)[number] | CodingToolId | "other";

const tools = {
  "claude-app": { name: "Claude", preview: "chat" },
  "claude-code": { name: "Claude Code", preview: "terminal" },
  codex: { name: "Codex", preview: "terminal" },
  cursor: { name: "Cursor", preview: "editor" },
  "copilot-cli": { name: "Copilot CLI", preview: "terminal" },
  "gemini-cli": { name: "Gemini CLI", preview: "terminal" },
  antigravity: { name: "Antigravity", preview: "terminal" },
  other: { name: "ui.agents.toolPicker.otherTool", preview: "other" },
} as const;

const groups = [
  {
    id: "chat",
    label: "ui.agents.toolPicker.chatGroup",
    icon: MessageSquare,
    ids: chatTools,
  },
  {
    id: "coding",
    label: "ui.agents.toolPicker.codingGroup",
    icon: SquareTerminal,
    ids: codingTools,
  },
  {
    id: "other",
    label: "ui.agents.toolPicker.otherGroup",
    icon: Plug,
    ids: otherTools,
  },
] as const;

const initialTools: readonly ToolId[] = ["claude-app", "claude-code", "codex"];
const allTools = groups.flatMap(({ ids }) => [...ids]);
// Gemini CLI stays recognized for connected agents and saved choices, while pickers offer Antigravity.
const pickerTools = allTools.filter((id) => id !== "gemini-cli");

function availableGroups(available: readonly ToolId[]) {
  return groups
    .map(({ ids, ...group }) => ({
      ...group,
      ids: ids.filter((id: ToolId) => available.includes(id)),
    }))
    .filter(({ ids }) => ids.length > 0);
}

function ToolName({ id, brand }: { id: ToolId; brand?: boolean }) {
  const t = useTranslations();
  return (
    <span className={styles.toolName}>
      {id === "other" ? (
        <>
          <Icon icon={Plug} />
          <span>{t(tools[id].name)}</span>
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

function nextStep(t: Translate, id: ToolId | null) {
  if (!id) return t("ui.agents.toolPicker.pickOne");
  const { name, preview } = tools[id];
  if (preview === "chat")
    return t("ui.agents.toolPicker.nextPictures", {
      tool: `\u2068${name}\u2069`,
    });
  if (id === "claude-code" || id === "codex" || id === "antigravity")
    return t("ui.agents.toolPicker.nextMessage", {
      tool: `\u2068${name}\u2069`,
    });
  return t("ui.agents.toolPicker.nextAddress", { brand: t("brand") });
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
  available = variant === "cards" ? initialTools : pickerTools,
  value,
  defaultValue = null,
  onValueChange,
  lastPicked,
  connected = [],
  disabled,
  disabledTools = [],
  connectAction,
}: ToolPickerProps) {
  const t = useTranslations();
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
        <h2 id={headingId}>{t("ui.agents.toolPicker.connectYourTool")}</h2>
        {variant !== "cards" && variant !== "phone" && connectAction && (
          <div className={styles.connectAction}>{connectAction}</div>
        )}
      </div>
      {variant === "phone" ? (
        <div className={styles.selectWrap}>
          <select
            aria-label={t("ui.agents.toolPicker.yourTool")}
            className={styles.select}
            value={current ?? ""}
            onChange={(event) => {
              choose(event.target.value as ToolId);
            }}
            disabled={disabled || options.length === 0}
          >
            <option value="" disabled>
              {t("ui.agents.toolPicker.chooseYourTool")}
            </option>
            {options.map(({ id: group, label, ids }) => (
              <optgroup label={t(label)} key={group}>
                {ids.map((id) => (
                  <option
                    value={id}
                    key={id}
                    disabled={disabledTools.includes(id)}
                  >
                    {id === "other" ? t(tools[id].name) : tools[id].name}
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
          {options.map(({ id: group, label, icon, ids }) => (
            <div
              className={styles.group}
              key={group}
              role="group"
              aria-label={t(label)}
            >
              <p className={styles.groupLabel} aria-hidden="true">
                {variant === "compact" && group !== "other" && (
                  <Icon icon={icon} />
                )}
                {variant === "cards" || group !== "other" ? t(label) : null}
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
          {nextStep(t, current)}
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
  const t = useTranslations();
  const noteId = useId();
  const note = card && (connected || lastPicked);
  return (
    <Radio
      className={styles.radio}
      value={id}
      disabled={disabled}
      aria-label={id === "other" ? t(tools[id].name) : tools[id].name}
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
              {t("ui.agents.toolPicker.connected")}
            </>
          ) : (
            t("ui.agents.toolPicker.lastPick")
          )}
        </span>
      )}
    </Radio>
  );
}

export interface ToolConnectionPopoverProps {
  className?: string;
  organization: string;
  organizationSlug: string;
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
  organizationSlug,
  available = pickerTools,
  initialTool,
  disabledTools = [],
  advanced,
  ...details
}: ToolConnectionPopoverProps) {
  const t = useTranslations();
  return (
    <PopoverContent className={cx(styles.connection, className)}>
      <PopoverTitle className={styles.connectionTitle}>
        {t.rich("ui.agents.toolPicker.connectTo", {
          organization,
          name: (chunks) => <bdi>{chunks}</bdi>,
        })}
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
        {availableGroups(available).map(({ id: group, label, icon, ids }) => (
          <div className={styles.connectionGroup} key={group}>
            {group !== "other" && (
              <p className={styles.connectionLabel}>
                <Icon icon={icon} />
                {t(label)}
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
                      organizationSlug={organizationSlug}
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
        {t.rich("ui.agents.toolPicker.connectionScope", {
          organization,
          name: (chunks) => <bdi>{chunks}</bdi>,
        })}
      </p>
      {advanced && (
        <Accordion>
          <AccordionItem value="server" className={styles.connectionItem}>
            <AccordionHeader>
              <AccordionTrigger className={styles.advancedTrigger}>
                {t("ui.agents.toolPicker.advancedUseAnotherServer")}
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
  organizationSlug,
  agentAddress,
  commands,
  skillHref,
  signInHref,
  pluginCommandsHref,
}: Pick<
  ToolConnectionPopoverProps,
  | "organizationSlug"
  | "agentAddress"
  | "commands"
  | "skillHref"
  | "signInHref"
  | "pluginCommandsHref"
> & { id: ToolId }) {
  const t = useTranslations();
  const skill = skillHref && (
    <Link className={styles.textAction} href={skillHref}>
      {t("ui.agents.toolPicker.lorebaysSkill", { brand: t("brand") })}
    </Link>
  );
  if (id === "claude-app") {
    return (
      <>
        <p>
          {t("ui.agents.toolPicker.addConnector", {
            tool: `\u2068${tools[id].name}\u2069`,
          })}
        </p>
        <CopyValue
          label={t("ui.agents.toolPicker.copyName")}
          value={`Lorebay · ${organizationSlug}`}
        />
        <CopyValue
          label={t("ui.agents.toolPicker.copyAddress")}
          value={agentAddress}
        />
        {skill}
      </>
    );
  }
  if (id === "other") {
    return (
      <>
        <p>
          {t("ui.agents.toolPicker.lorebaysAddressForAgents", {
            brand: t("brand"),
          })}
        </p>
        <CopyValue
          label={t("ui.agents.toolPicker.copyAddress")}
          value={agentAddress}
        />
        <div className={styles.detailsLinks}>
          {skill}
          {signInHref && (
            <Link className={styles.textAction} href={signInHref}>
              {t("ui.agents.toolPicker.howItSignsIn")}
            </Link>
          )}
        </div>
        <p className={styles.connectionStatus}>
          {t("ui.agents.toolPicker.notConnectedYet")}
        </p>
      </>
    );
  }

  const plugin = id === "claude-code" || id === "codex";
  return (
    <>
      <div className={styles.command}>
        <CommandCopy value={commands[id]} />
        <span>
          {plugin
            ? t("ui.agents.toolPicker.installsPlugin", { brand: t("brand") })
            : t("ui.agents.toolPicker.addsAddress", { brand: t("brand") })}
        </span>
      </div>
      {plugin && pluginCommandsHref && (
        <Link className={styles.textAction} href={pluginCommandsHref}>
          {t("ui.agents.toolPicker.pluginCommands")}
        </Link>
      )}
    </>
  );
}

function CopyValue({ value, label }: { value: string; label: string }) {
  const text = useRef<HTMLSpanElement>(null);
  return (
    <div className={styles.copyValue}>
      <span ref={text} dir="ltr">
        {value}
      </span>
      <ValueCopyButton
        iconOnly
        size="sm"
        label={label}
        text={value}
        selectionRef={text}
        persistFailure
        disabled={!value}
      />
    </div>
  );
}

function CommandCopy({ value }: { value?: string }) {
  const t = useTranslations();
  const [feedback, setFeedback] = useState<"success" | "error">();
  const [manualAttempt, setManualAttempt] = useState(0);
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
      setManualAttempt((attempt) => attempt + 1);
      setFeedback("error");
    }
  }

  const manual = feedback === "error" && value;

  return (
    <>
      <Button
        type="button"
        leadingIcon={Copy}
        disabled={!value}
        successLabel={t("ui.agents.toolPicker.copied")}
        successful={feedback === "success"}
        onClick={() => {
          void copy();
        }}
      >
        {t("ui.agents.toolPicker.copyTheCommand")}
      </Button>
      <span className={styles.copyFeedback} role="status">
        {feedback === "success" ? t("ui.agents.toolPicker.copied") : ""}
      </span>
      {manual && (
        <ManualCopy
          key={manualAttempt}
          value={manual}
          label={t("ui.agents.toolPicker.commandToCopyByHand")}
        />
      )}
    </>
  );
}
