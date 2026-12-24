import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { Fragment } from "react";
import type { Translate } from "../../../../messages";
import { partClassName } from "../../../styles/part-class-name";
import { HarnessLogo, type HarnessLogoProps } from "../../agents/harness-logo";
import { agentNameForReader } from "../agent-name";
import styles from "./provenance-line.module.css";

export type ProvenanceSegment =
  | {
      kind: "agent";
      name: string;
      forName?: string;
      forId?: string;
      viewerId?: string;
      viewer?: string;
      harness?: Pick<HarnessLogoProps, "harness" | "provenance">;
    }
  | { kind: "action"; action: string; actor: string; date?: string }
  | { kind: "channel" | "text"; text: string };

export type ProvenanceLineProps = Omit<PartProps<"span">, "children"> & {
  segments: readonly ProvenanceSegment[];
};

function Segment({
  segment,
  t,
}: {
  segment: ProvenanceSegment;
  t: Translate;
}) {
  switch (segment.kind) {
    case "agent": {
      const keepYou = segment.forName === "you";
      const displayName =
        segment.forName && !keepYou
          ? agentNameForReader(
              t,
              segment.name,
              { id: segment.forId, name: segment.forName },
              segment.viewerId || segment.viewer
                ? { id: segment.viewerId, name: segment.viewer }
                : undefined,
            )
          : segment.name;
      return (
        <>
          <strong>{displayName}</strong>
          {segment.harness && (
            <>
              {" "}
              <HarnessLogo {...segment.harness} />
            </>
          )}
          {keepYou && " for you"}
        </>
      );
    }
    case "action":
      return (
        <>
          {segment.action} by <strong>{segment.actor}</strong>
          {segment.date && `, ${segment.date}`}
        </>
      );
    default:
      return segment.text;
  }
}

export function ProvenanceLine({
  segments,
  className,
  render,
  ...props
}: ProvenanceLineProps) {
  const t = useTranslations();
  const own = {
    className: partClassName(styles.line, className),
    children: segments.map((segment, index) => (
      <Fragment key={index}>
        {index > 0 && " · "}
        <Segment segment={segment} t={t} />
      </Fragment>
    )),
  };
  return renderElement("span", mergeProps(own, props), render);
}
