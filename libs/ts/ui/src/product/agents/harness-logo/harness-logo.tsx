"use client";

import { CircleCheck, CircleHelp, Plug, Terminal } from "lucide-react";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { Icon } from "../../../icon";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "../../../primitives/tooltip";
import { cx } from "../../../styles/cx";
import { harnessMarks } from "./harness-marks";
import styles from "./harness-logo.module.css";

const harnesses = [
  {
    id: "claude-code",
    name: "Claude Code",
    mark: "claude",
    aliases: ["claude"],
  },
  { id: "claude-app", name: "Claude app", mark: "claude", aliases: [] },
  { id: "codex", name: "Codex", mark: "openai", aliases: ["codex cli"] },
  { id: "chatgpt", name: "ChatGPT", mark: "openai", aliases: [] },
  { id: "cursor", name: "Cursor", mark: "cursor", aliases: [] },
  { id: "gemini-cli", name: "Gemini CLI", mark: "gemini", aliases: ["gemini"] },
  {
    id: "copilot-cli",
    name: "Copilot CLI",
    mark: "copilot",
    aliases: ["copilot"],
  },
] as const;

export function resolveHarness(harness?: string) {
  const name = harness?.trim() || "Custom client";
  const key = name.toLowerCase();
  const exact = harnesses.find(
    (entry) =>
      key === entry.id ||
      key === entry.name.toLowerCase() ||
      entry.aliases.some((alias) => key === alias),
  );
  const match =
    exact ??
    harnesses.find((entry) => key.startsWith(`${entry.name.toLowerCase()} `)) ??
    harnesses.find((entry) =>
      entry.aliases.some((alias) => key.startsWith(`${alias} `)),
    );
  return { name: match?.name ?? name, mark: match?.mark };
}

export type HarnessProvenance = "verified" | "declared" | "unknown" | "missing";

const provenanceDetails = {
  verified: "Verified: Lorebay confirmed this from the tool's own sign-in.",
  declared: "Self-declared: the agent told Lorebay which tool it runs on.",
  unknown: "Lorebay can't tell which tool this agent runs on.",
} satisfies Record<Exclude<HarnessProvenance, "missing">, string>;

export interface HarnessLogoProps {
  /** A known harness identifier or a custom client's display name. */
  harness?: string;
  /** How Lorebay knows the harness. Missing omits the logo. */
  provenance?: HarnessProvenance;
  variant?: "monochrome" | "brand";
  size?: "row" | "header";
  /** Use nested when the logo sits inside a link or other interactive control. */
  presentation?: "icon" | "named" | "nested";
  className?: string;
}

export function HarnessLogo({
  harness,
  provenance,
  variant = "monochrome",
  size = "row",
  presentation = "icon",
  className,
}: HarnessLogoProps) {
  if (provenance === "missing") {
    return presentation === "named" ? (
      <span className={cx(styles.strength, className)}>No tool given</span>
    ) : null;
  }
  if (provenance === "unknown" && presentation === "named") {
    return <span className={cx(styles.strength, className)}>Tool unknown</span>;
  }

  const { name, mark } = resolveHarness(
    provenance === "unknown" ? "Unknown tool" : harness,
  );
  const detail = provenance && provenanceDetails[provenance];
  const markProps = {
    "data-mark": mark,
    "data-size": size,
    "data-variant": variant,
  };
  const glyph = mark ? (
    <svg
      className={styles.glyph}
      viewBox="0 0 24 24"
      fill="currentColor"
      aria-hidden="true"
    >
      <path d={harnessMarks[mark]} />
    </svg>
  ) : (
    <Icon
      icon={/terminal|cli/i.test(name) ? Terminal : Plug}
      className={styles.glyph}
    />
  );

  if (presentation === "named") {
    const identity = (
      <span className={cx(styles.named, !provenance && className)}>
        <span {...markProps} className={styles.mark}>
          {glyph}
        </span>
        <span className={styles.name}>{name}</span>
      </span>
    );
    if (!provenance) return identity;
    return (
      <span className={cx(styles.strength, className)}>
        {provenance === "verified" ? (
          <>
            {identity}
            <span aria-hidden="true">·</span>
            <span className={styles.strengthCue}>
              <Icon icon={CircleCheck} className={styles.verifiedIcon} />
              verified
            </span>
          </>
        ) : (
          <>
            <span className={styles.strengthCue}>
              <Icon icon={CircleHelp} />
              says it's
            </span>
            {identity}
          </>
        )}
      </span>
    );
  }

  return (
    <HarnessTooltip
      name={name}
      detail={detail}
      nested={presentation === "nested"}
      markProps={markProps}
      className={className}
    >
      {glyph}
    </HarnessTooltip>
  );
}

interface HarnessTooltipProps {
  name: string;
  detail?: string;
  nested: boolean;
  markProps: {
    "data-mark": keyof typeof harnessMarks | undefined;
    "data-size": NonNullable<HarnessLogoProps["size"]>;
    "data-variant": NonNullable<HarnessLogoProps["variant"]>;
  };
  className?: string;
  children: ReactNode;
}

function HarnessTooltip({
  name,
  detail,
  nested,
  markProps,
  className,
  children,
}: HarnessTooltipProps) {
  const [open, setOpen] = useState(false);
  const [hovered, setHovered] = useState(false);
  const hoverDismissed = useRef(false);

  useEffect(() => {
    if (!open && !hovered) return;
    const dismissOnScroll = () => {
      hoverDismissed.current = true;
      setOpen(false);
    };
    // ui-sdk handles Escape after opening; remember it during the hover delay too.
    const dismissPendingOnEscape = (event: KeyboardEvent) => {
      if (event.key === "Escape") hoverDismissed.current = true;
    };
    window.addEventListener("scroll", dismissOnScroll, {
      capture: true,
      passive: true,
    });
    if (hovered)
      window.addEventListener("keydown", dismissPendingOnEscape, true);
    return () => {
      window.removeEventListener("scroll", dismissOnScroll, true);
      window.removeEventListener("keydown", dismissPendingOnEscape, true);
    };
  }, [open, hovered]);

  return (
    <Tooltip
      toggleable={!nested}
      type={detail ? "description" : "label"}
      open={open}
      onOpenChange={(next, details) => {
        if (
          next &&
          details.reason === "trigger-hover" &&
          hoverDismissed.current
        ) {
          details.cancel();
          return;
        }
        setOpen(next);
      }}
    >
      <TooltipTrigger
        {...markProps}
        className={cx(
          styles.mark,
          nested ? undefined : styles.trigger,
          className,
        )}
        aria-label={name}
        onPointerEnter={(event) => {
          if (event.pointerType !== "mouse") return;
          hoverDismissed.current = false;
          setHovered(true);
        }}
        onPointerLeave={(event) => {
          if (event.pointerType === "mouse") setHovered(false);
        }}
        render={
          nested
            ? (props) => (
                <span
                  {...props}
                  role="img"
                  tabIndex={undefined}
                  aria-label={name}
                />
              )
            : undefined
        }
      >
        {children}
      </TooltipTrigger>
      <TooltipContent align="center" sideOffset={10}>
        {detail ? (
          <>
            <span aria-hidden="true">{name}</span>
            <span className={styles.detail}>{detail}</span>
          </>
        ) : (
          name
        )}
      </TooltipContent>
    </Tooltip>
  );
}
