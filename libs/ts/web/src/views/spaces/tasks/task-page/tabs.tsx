import { useTranslations } from "#translator";
import { Icon } from "@lorebay/ui/icon";
import { ChevronDown } from "lucide-react";
import type { ReactNode } from "react";
import { Mark, Name } from "./frame";
import type { TaskView } from "./use-task";
import css from "./tabs.module.css";

export function WhenAppeared({ view, id }: { view: TaskView; id: string }) {
  const t = useTranslations();
  if (view.historyLocations?.[id] === undefined) return null;
  return (
    <button
      type="button"
      className={css.evidence}
      onClick={() => {
        view.whenAppeared(id);
      }}
    >
      {t("web.tasks.taskPage.whenAppeared")}
    </button>
  );
}

export function Row({
  disc,
  name,
  meta,
  open,
  onOpen,
  children,
}: {
  disc?: ReactNode;
  name: ReactNode;
  meta?: ReactNode;
  open: boolean;
  onOpen: () => void;
  children?: ReactNode;
}) {
  return (
    <li>
      <button
        type="button"
        className={css.row}
        data-disc={disc ? "" : undefined}
        aria-expanded={open}
        onClick={onOpen}
      >
        {disc}
        <span className={css.name}>{name}</span>
        {meta && <span className={css.meta}>{meta}</span>}
        <Icon icon={ChevronDown} className={css.chevron} />
      </button>
      {open && <div className={css.body}>{children}</div>}
    </li>
  );
}

export function StaticRow({
  name,
  meta,
}: {
  name: ReactNode;
  meta: ReactNode;
}) {
  return (
    <li>
      <div className={css.staticRow}>
        <span className={css.name}>{name}</span>
        <span className={css.meta}>{meta}</span>
      </div>
    </li>
  );
}

export function Says({
  words,
  about,
  agent,
  harness,
}: {
  words: string;
  about: string;
  agent: string;
  harness?: string;
}) {
  return (
    <div className={css.quote}>
      <Mark name={agent} size="md" />
      <p>
        <q>{words}</q>
        <small>
          <Name name={agent} harness={harness} />
          {about}
        </small>
      </p>
    </div>
  );
}

/** Closes the result with its headline when the line under the title says who decided. */
export function Headline({ view }: { view: TaskView }) {
  const t = useTranslations();
  return view.headline ? (
    <Says
      words={view.headline}
      about={t("web.tasks.taskPage.onVersionSuffix", {
        version: view.version,
      })}
      agent={view.scene.agent}
      harness={view.scene.harness}
    />
  ) : null;
}
