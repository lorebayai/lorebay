import type { PartProps } from "@ui-sdk/react/primitive";
import { useId, type ReactNode } from "react";
import { Section, SectionHeading } from "../section";
import styles from "./cta-section.module.css";

export type CtaSectionProps = Omit<
  PartProps<"section">,
  "title" | "children"
> & {
  title: ReactNode;
  description?: ReactNode;
  actions: ReactNode;
  visual?: ReactNode;
};

export function CtaSection({
  title,
  description,
  actions,
  visual,
  ...props
}: CtaSectionProps) {
  const titleId = useId();
  const hasVisual = visual != null && typeof visual !== "boolean";

  return (
    <Section {...props} titleId={titleId}>
      <div className={styles.panel}>
        <div className={styles.text}>
          <SectionHeading
            id={titleId}
            title={title}
            description={description}
          />
          <div className={styles.actions}>{actions}</div>
        </div>
        {hasVisual && <div className={styles.visual}>{visual}</div>}
      </div>
    </Section>
  );
}
