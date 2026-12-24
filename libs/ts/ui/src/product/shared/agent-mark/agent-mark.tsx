import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { Tile, type TileProps } from "../../../primitives/tile";
import { partClassName } from "../../../styles/part-class-name";
import { InlineOverflow } from "../../../styles/inline-overflow";
import { HarnessLogo, type HarnessProvenance } from "../../agents/harness-logo";
import { agentNameForReader } from "../agent-name";
import { StatusLabel, type StatusState } from "../status-label";
import styles from "./agent-mark.module.css";

export type AgentMarkProps = Omit<PartProps<"span">, "children"> & {
  name: string;
  letter?: string;
  tone?: Exclude<TileProps["tone"], "inverse">;
  /** Gives a stopped agent a sunken tile, outline ring, and muted ink. Overrides the tile tint. */
  muted?: boolean;
  variant?: "inline" | "plain" | "header" | "picker";
  description?: string;
  /** Forces the header's stacked or horizontal arrangement. Omit to follow the viewport. */
  stacked?: boolean;
  harness?: string;
  provenance?: HarnessProvenance;
  /** The sponsor's full name. Shown before the agent's name for other readers. */
  sponsor?: string;
  sponsorId?: string;
  viewer?: string;
  viewerId?: string;
  status?: {
    state: StatusState<"agent">;
    who?: string;
    viewer?: string;
    since?: string;
  };
  /** Removes the logo's own focus stop when an inline mark is inside a control. */
  nested?: boolean;
};

export function AgentMark({
  name,
  letter,
  tone,
  muted,
  variant = "inline",
  description,
  stacked,
  harness,
  provenance,
  sponsor,
  sponsorId,
  viewer,
  viewerId,
  status,
  nested = false,
  className,
  render,
  ...props
}: AgentMarkProps) {
  const t = useTranslations();
  const header = variant === "header";
  const picker = variant === "picker";
  const sponsorName = sponsor?.trim();
  const displayName = sponsorName
    ? agentNameForReader(
        t,
        name,
        { id: sponsorId, name: sponsorName },
        viewerId || viewer ? { id: viewerId, name: viewer } : undefined,
      )
    : name;
  const showHarness =
    provenance !== "missing" &&
    (harness !== undefined || provenance !== undefined);

  return renderElement(
    "span",
    mergeProps(
      {
        className: partClassName(styles.mark, className),
        "data-muted": muted || undefined,
        "data-variant": variant,
        "data-stacked": header ? stacked : undefined,
        children: (
          <>
            <Tile
              className={styles.tile}
              letter={letter ?? Array.from(name.trim())[0] ?? ""}
              tone={tone}
              size={header ? "md" : "sm"}
            />
            <span className={styles.text}>
              <span className={styles.line}>
                <InlineOverflow
                  as="span"
                  className={styles.name}
                  scrollFromControl
                >
                  {displayName}
                </InlineOverflow>
                {showHarness && (
                  <HarnessLogo
                    harness={harness}
                    provenance={provenance}
                    presentation={
                      header ? "named" : nested || picker ? "nested" : "icon"
                    }
                    size={header ? "header" : "row"}
                    className={styles.harness}
                  />
                )}
                {status && (
                  <StatusLabel
                    viewer={viewer}
                    {...status}
                    object="agent"
                    className={styles.status}
                  />
                )}
              </span>
              {description && (
                <span className={styles.description}>{description}</span>
              )}
            </span>
          </>
        ),
      },
      props,
    ),
    render,
  );
}
