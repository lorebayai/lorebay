import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { useState } from "react";
import { copyText } from "../../../../shell/copy-text";
import { followRouteLink } from "../../../../shell/route-navigation";
import { RecordPanel } from "@lorebay/ui/goal-live-road";
import { Link } from "@lorebay/ui/link";
import type { ReactNode } from "react";
import type { TaskLiveRecord } from "./model";
import type { TaskPanelContext } from "./panel-context";

export function PanelFrame({
  view,
  title,
  context,
  children,
  actions,
  document,
}: {
  view: TaskPanelContext;
  title: string;
  context?: ReactNode;
  children: ReactNode;
  actions?: ReactNode;
  document?: boolean;
}) {
  return (
    <RecordPanel
      title={title}
      context={context}
      foot={actions}
      phone={view.phone}
      overlay
      addressKey={
        view.target.kind +
        ("id" in view.target ? ":" + view.target.id : "") +
        (view.target.kind === "file"
          ? ":" + String(view.target.version ?? "latest")
          : "") +
        ":" +
        title
      }
      taskRecord={document ? "document" : "standard"}
      close={view.close}
      returnFocus={view.returnFocus}
      {...view.lifecycle}
    >
      {children}
    </RecordPanel>
  );
}

export function RecordRevision({
  view,
  record,
}: {
  view: TaskPanelContext;
  record: Pick<TaskLiveRecord, "key" | "keyHref" | "revision">;
}) {
  const t = useTranslations();
  const format = useFormats();
  const revision = format.number(record.revision);
  if (!record.key) return t("web.outlines.task.revisionOnly", { revision });
  if (record.keyHref)
    return t.rich("web.outlines.task.revisionLinked", {
      id: record.key,
      revision,
      link: (chunks) => (
        <PageLink href={record.keyHref ?? ""} navigate={view.onNavigate}>
          {chunks}
        </PageLink>
      ),
    });
  return t("web.outlines.task.revision", { id: record.key, revision });
}

export function PageLink({
  href,
  navigate,
  children,
}: {
  href: string;
  navigate: (href: string) => void;
  children: ReactNode;
}) {
  if (!href) return children;
  return (
    <Link
      href={href}
      onClick={(event) => {
        followRouteLink(event, href, navigate);
      }}
    >
      {children}
    </Link>
  );
}

export function useLiveLinkCopy(
  liveHref: string,
  onCopy: (href: string) => void,
) {
  const t = useTranslations();
  const [manual, setManual] = useState<{ href: string; value: string }>();
  const [manualAttempt, setManualAttempt] = useState(0);
  return {
    copy: (href: string) => {
      if (!liveHref || href !== liveHref) return;
      const value = new URL(href, document.baseURI).href;
      void copyText(value)
        .then(
          () => {
            setManual(undefined);
            onCopy(href);
          },
          () => {
            setManualAttempt((attempt) => attempt + 1);
            setManual({ href, value });
          },
        )
        .catch(() => {});
    },
    manual:
      manual && manual.href === liveHref ? (
        <ManualCopy
          key={manualAttempt}
          label={t("web.outlines.task.liveViewLinkManual")}
          data-testid="live-link-manual"
          value={manual.value}
        />
      ) : null,
  };
}
