import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { Fragment, type ReactNode } from "react";
import { partClassName } from "../../../styles/part-class-name";
import { HarnessLogo, type HarnessLogoProps } from "../../agents/harness-logo";
import styles from "./provenance-line.module.css";

export type ProvenanceSegment =
  | {
      kind: "agent";
      name: string;
      bareName?: string;
      forName?: string;
      harness?: Pick<HarnessLogoProps, "harness" | "provenance">;
    }
  | { kind: "action"; action: string; actor: string; date?: string }
  | { kind: "channel"; text: string }
  | { kind: "text"; text: ReactNode };

export type ProvenanceLineProps = Omit<PartProps<"span">, "children"> & {
  segments: readonly ProvenanceSegment[];
};

function Segment({ segment }: { segment: ProvenanceSegment }) {
  const t = useTranslations();
  switch (segment.kind) {
    case "agent":
      return (
        <>
          <strong>
            <bdi>{segment.name}</bdi>
          </strong>
          {segment.harness && (
            <>
              {" "}
              <HarnessLogo
                {...segment.harness}
                namedBy={segment.bareName ?? segment.name}
              />
            </>
          )}
          {segment.forName && (
            <>
              {" "}
              {t.rich("ui.shared.provenanceLine.forName", {
                name: segment.forName,
                v: (value) => <bdi>{value}</bdi>,
              })}
            </>
          )}
        </>
      );
    case "action":
      return t.rich("ui.shared.provenanceLine.action", {
        action: segment.action,
        actor: segment.actor,
        hasDate: segment.date ? "yes" : "no",
        date: segment.date ?? "",
        strong: (chunks) => <strong>{chunks}</strong>,
        v: (value) => <bdi>{value}</bdi>,
      });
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
