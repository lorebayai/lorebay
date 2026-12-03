import type { PartProps } from "@ui-sdk/react/primitive";
import { useId, type ReactNode } from "react";
import { Section, SectionHeading } from "../section";
import styles from "./feature-section.module.css";

export type FeatureSectionProps = Omit<
  PartProps<"section">,
  "title" | "children"
> & {
  eyebrow?: string;
  title: ReactNode;
  description?: ReactNode;
  actions?: ReactNode;
  visual: ReactNode;
  visualSide?: "start" | "end";
};

export function FeatureSection({
  eyebrow,
  title,
  description,
  actions,
  visual,
  visualSide = "end",
  ...props
}: FeatureSectionProps) {
  const titleId = useId();

  return (
    <Section {...props} titleId={titleId} data-visual-side={visualSide}>
      <div className={styles.layout}>
        <div className={styles.text}>
          <SectionHeading
            id={titleId}
            eyebrow={eyebrow}
            title={title}
            description={description}
          />
          {actions != null && <div className={styles.actions}>{actions}</div>}
        </div>
        <div className={styles.visual}>{visual}</div>
      </div>
    </Section>
  );
}
