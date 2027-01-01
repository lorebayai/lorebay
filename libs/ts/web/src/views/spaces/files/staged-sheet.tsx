"use client";

import { useTranslations } from "#translator";
import { AgentMark } from "@lorebay/ui/agent-mark";
import { Button } from "@lorebay/ui/button";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { FactList, type Fact } from "@lorebay/ui/fact-list";
import { useFormats } from "@lorebay/ui/format";
import { harnessNamedBy, resolveHarness } from "@lorebay/ui/harness-logo";
import { IconButton } from "@lorebay/ui/icon-button";
import { ArrowLeft, ChevronRight } from "lucide-react";
import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import {
  PhoneWorkspaceFooter,
  usePhoneWorkspaceFooterReady,
} from "../../../shell/app-frame";
import type { FileActor } from "./file-view/file-record";
import css from "./staged-sheet.module.css";

export function StagedSheet({
  title,
  phone,
  panel,
  headingLevel,
  back,
  toolbar,
  glyph,
  meta,
  end,
  warning,
  children,
  facts,
  details,
  primary,
  secondary,
  detailsOpen: controlled,
  onDetailsOpenChange,
  banner,
}: {
  title: string;
  phone: boolean;
  panel?: boolean;
  headingLevel?: 1 | 2;
  back?: ReactNode;
  toolbar?: ReactNode;
  glyph: ReactNode;
  meta: ReactNode;
  end?: string;
  warning?: ReactNode;
  banner?: ReactNode;
  children?: ReactNode;
  facts?: readonly Fact[];
  details?: ReactNode;
  primary?: ReactNode;
  secondary?: ReactNode;
  detailsOpen?: boolean;
  onDetailsOpenChange?: (open: boolean) => void;
}) {
  const t = useTranslations();
  const id = useId();
  const Heading = headingLevel === 2 ? "h2" : "h1";
  const [open, setOpen] = useState(false);
  const expanded = controlled ?? open;
  const change = onDetailsOpenChange ?? setOpen;
  const detailPage = phone && expanded && Boolean(details);
  const [clipped, setClipped] = useState(false);
  const header = useRef<HTMLHeadingElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const returning = useRef(false);
  const footerReady = usePhoneWorkspaceFooterReady();
  useLayoutEffect(() => {
    const heading = header.current;
    if (!phone || !heading) return;
    if (detailPage) {
      heading.focus();
      return;
    }
    const measure = () => {
      setClipped(heading.scrollWidth > heading.clientWidth);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(heading);
    return () => {
      observer.disconnect();
    };
  }, [phone, detailPage, title]);
  useLayoutEffect(() => {
    if (
      !detailPage &&
      (footerReady || panel) &&
      returning.current &&
      trigger.current
    ) {
      trigger.current.focus();
      returning.current = false;
    }
  }, [detailPage, footerReady, panel]);

  const dock = (
    <div className={css.dock}>
      {primary}
      {secondary}
      {details && (
        <Button
          ref={trigger}
          variant="ghost"
          size="page-action"
          trailingIcon={ChevronRight}
          onClick={() => {
            change(true);
          }}
        >
          {t("web.files.stagedSheet.seeDetails")}
        </Button>
      )}
    </div>
  );
  return (
    <article
      className={css.page}
      data-staged-sheet=""
      data-panel={panel || undefined}
      data-phone={phone || undefined}
      data-phone-bleed={phone && !panel ? "" : undefined}
      aria-labelledby={id}
    >
      <div className={css.bar} data-phone-header={phone ? "" : undefined}>
        {detailPage ? (
          <IconButton
            icon={ArrowLeft}
            label={t("web.files.fileView.backToFile")}
            onClick={() => {
              returning.current = true;
              change(false);
            }}
          />
        ) : (
          back
        )}
        {phone && (
          <Heading ref={header} id={id} tabIndex={detailPage ? -1 : undefined}>
            {detailPage ? t("web.files.stagedSheet.details") : title}
          </Heading>
        )}
        {!detailPage && toolbar && <div className={css.toolbar}>{toolbar}</div>}
      </div>
      {banner}
      <div className={css.stage} data-details={detailPage || undefined}>
        {phone && !detailPage && warning}
        <div className={css.sheet}>
          {detailPage ? (
            <>
              <div className={css.detailHeader}>
                {glyph}
                <div>
                  <p className={css.detailTitle} dir="auto">
                    {title}
                  </p>
                  <div>
                    {end ? <bdi className={css.metaValue}>{end}</bdi> : meta}
                  </div>
                </div>
              </div>
              {details}
            </>
          ) : (
            <>
              <div className={css.meta}>
                {glyph}
                {meta}
                {end && (
                  <bdi className={[css.metaEnd, css.metaValue].join(" ")}>
                    {end}
                  </bdi>
                )}
              </div>
              {(!phone || clipped) && (
                <Heading
                  id={phone ? undefined : id}
                  aria-hidden={phone || undefined}
                  className={css.title}
                  dir="auto"
                >
                  {title}
                </Heading>
              )}
              {!phone && warning}
              {children}
              {facts && <SheetFacts facts={facts} />}
              {!phone && details && (
                <Disclosure
                  className={css.disclosure}
                  open={expanded}
                  onOpenChange={change}
                >
                  <DisclosureTrigger
                    className={css.detailsTrigger}
                    variant="detail"
                  >
                    {expanded
                      ? t("web.files.stagedSheet.hideDetails")
                      : t("web.files.stagedSheet.seeDetails")}
                  </DisclosureTrigger>
                  <DisclosurePanel className={css.detailPanel}>
                    <div className={css.detailContent}>{details}</div>
                  </DisclosurePanel>
                </Disclosure>
              )}
              {!phone && (secondary || primary) && (
                <>
                  <div className={css.actions}>
                    {secondary}
                    {primary}
                  </div>
                  <div className={css.stackedActions}>
                    {primary}
                    {secondary}
                  </div>
                </>
              )}
            </>
          )}
        </div>
      </div>
      {phone &&
        !detailPage &&
        (primary || secondary || details) &&
        (panel ? dock : <PhoneWorkspaceFooter>{dock}</PhoneWorkspaceFooter>)}
    </article>
  );
}

export function SheetFacts({ facts }: { facts: readonly Fact[] }) {
  const visible = facts.filter(({ value }) => Boolean(value));
  return visible.length ? (
    <FactList
      className={css.facts}
      variant="sheet"
      valueStyle="plain"
      facts={visible}
    />
  ) : null;
}

const agentTones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

export function SheetAgentMark({
  actor,
  name = actor.name,
  labelled = false,
}: {
  actor: FileActor;
  name?: string;
  labelled?: boolean;
}) {
  const format = useFormats();
  const bareName = actor.bareName ?? actor.name;
  const tool =
    labelled && actor.harness && !harnessNamedBy(bareName, actor.harness)
      ? resolveHarness(actor.harness).name
      : undefined;
  return (
    <AgentMark
      className={
        !labelled && actor.harness !== undefined ? css.agentMark : undefined
      }
      name={name}
      bareName={actor.bareName}
      harness={actor.harness}
      tone={agentTones[actor.tint ?? 1]}
      size="sm"
      badge="corner"
      hideName
      nested
      role={labelled ? "img" : undefined}
      title={labelled ? name : undefined}
      aria-label={
        tool
          ? format.list([`\u2068${name}\u2069`, `\u2068${tool}\u2069`], "comma")
          : labelled
            ? name
            : undefined
      }
    />
  );
}
