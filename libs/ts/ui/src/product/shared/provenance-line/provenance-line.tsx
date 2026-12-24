import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { Fragment } from "react";
import { partClassName } from "../../../styles/part-class-name";
import { HarnessLogo, type HarnessLogoProps } from "../../agents/harness-logo";
import styles from "./provenance-line.module.css";

export type ProvenanceSegment =
  | {
      kind: "agent";
      name: string;
      forName?: string;
      harness?: Pick<HarnessLogoProps, "harness" | "provenance">;
    }
  | { kind: "action"; action: string; actor: string; date?: string }
  | { kind: "channel" | "text"; text: string };

export type ProvenanceLineProps = Omit<PartProps<"span">, "children"> & {
  segments: readonly ProvenanceSegment[];
};

function Segment({ segment }: { segment: ProvenanceSegment }) {
  switch (segment.kind) {
    case "agent":
      return (
        <>
          <strong>{segment.name}</strong>
          {segment.harness && (
            <>
              {" "}
              <HarnessLogo {...segment.harness} />
            </>
          )}
          {segment.forName && ` for ${segment.forName}`}
        </>
      );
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
  const own = {
    className: partClassName(styles.line, className),
    children: segments.map((segment, index) => (
      <Fragment key={index}>
        {index > 0 && " · "}
        <Segment segment={segment} />
      </Fragment>
    )),
  };
  return renderElement("span", mergeProps(own, props), render);
}
