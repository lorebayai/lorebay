import { useTranslations } from "#translator";
import css from "./entry-workflow.module.css";

export function ProposalEraseEffects({ items }: { items?: readonly string[] }) {
  const t = useTranslations();
  return (
    <div className={css.proposalEraseEffects}>
      <p>
        {t("web.knowledgeErase.eraseProposalDescription", {
          brand: t("brand"),
        })}
      </p>
      {/* The preview ends with a summary. The dialog presents that summary and its recall note separately. */}
      {items?.slice(0, -1).map((line) => (
        <p key={line}>{line}</p>
      ))}
    </div>
  );
}
