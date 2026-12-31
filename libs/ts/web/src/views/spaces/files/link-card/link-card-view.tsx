"use client";

import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import { personLabel } from "@lorebay/ui/person-label";
import { isReleased } from "../../../../capabilities";
import { FrameWebBase } from "../../../../shell/app-frame";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import {
  allowedRouteHref,
  allowedSourceHref,
  followRouteLink,
  sceneScopeKey,
  viewStateKey,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import { copyText } from "../../../../shell/copy-text";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import {
  FileOperations,
  useFileOperations,
} from "../file-view/file-view-activity";
import { fileSource } from "../file-view/file-record";
import type {
  FileActionResult,
  FileActionSubject,
} from "../file-view/file-view";
import { Button } from "@lorebay/ui/button";
import { Icon } from "@lorebay/ui/icon";
import { IconButton } from "@lorebay/ui/icon-button";
import { Link } from "@lorebay/ui/link";
import { LinkGlyph } from "@lorebay/ui/link-card";
import { linkReportDisplayName } from "@lorebay/ui/link-report-format";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import { OutcomeLine, OutcomeRefresh } from "@lorebay/ui/outcome-line";
import { PhoneSheetAction } from "@lorebay/ui/phone-sheet";
import {
  PinMenuItems,
  PinMoreSheet,
  type RecordPinControls,
  readerPin,
} from "@lorebay/ui/pin-button";
import { useSidePanelClose } from "@lorebay/ui/side-panel";
import { Face } from "@lorebay/ui/space-list";
import { Notice } from "@lorebay/ui/notice";
import { Tooltip, TooltipTrigger, TooltipContent } from "@lorebay/ui/tooltip";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { usePinUndoOrigin } from "../../../../shell/pin-undo";
import { OfflineNotice } from "../../../../shell/state-view";
import { FrameOfflineNotice } from "../../../../shell/frame-offline-notice";
import {
  ArrowLeft,
  ChevronDown,
  Clock,
  Link2Off,
  Copy,
  Ellipsis,
  ExternalLink,
  Link as LinkIcon,
} from "lucide-react";
import {
  useContext,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { keepTogether } from "../../space-words";
import type { FileActor } from "../file-view/file-record";
import { SheetAgentMark, SheetFacts, StagedSheet } from "../staged-sheet";
import css from "../staged-sheet.module.css";

export interface LinkReporter {
  id: string;
  name: string;
  former?: boolean;
}

export interface LinkCardRecord {
  id: string;
  recordHref: string;
  version: number;

  title: string;
  href: string;
  host: string;
  source: string;
  kind: string;
  author: FileActor;
  sponsor: string;
  sponsorFormer?: boolean;
  date: string;
  summary: string;
  live?: boolean;
  versionLabel?: string;
  status: string;
  statusAge?: string;
  statusAt?: string;
  statusExact?: string;
  statusStale?: boolean;
  recordedAt?: string;
  copyDate?: string;
  copyAt?: string;
  access: string;
  accessKind?: "space" | "org" | "restricted" | "unknown" | "people";
  check?: { title: string; href: string };
  task: { title: string; key: string; href: string };
  sampleCopy: readonly string[];
  reporters: readonly LinkReporter[];
  reportedOn?: string;
}
export interface LinkCardViewProps extends SceneNavigation {
  record: LinkCardRecord;
  phone: boolean;
  panel?: boolean;
  headingLevel?: 1 | 2;
  pin?: RecordPinControls;
  hideFrameNotices?: boolean;
  hideBack?: boolean;
  spaceBanner?: ReactNode;
  fileContext?: {
    backLabel?: string;
    onBack: () => void;
    role?: string;
    goal?: { title: string; href: string };
    workState?: string;
    versions: readonly { number: number; label: string; onOpen: () => void }[];
  };
  offline?: boolean;
  mayReport?: boolean;
  namespaceId: string;
  viewerId: string;
  onReport: (
    reported: boolean,
    subject: FileActionSubject,
  ) => FileActionResult | Promise<FileActionResult>;
  reportRead?: number;
  onCheckReport?: () => void;
  onNavigate?: (href: string) => void;
  onRetry: () => void;
}

export function LinkCardView(props: LinkCardViewProps) {
  const frameBase = useContext(FrameWebBase);
  const { namespaceId, spaceId, navigation, record, viewerId } = props;
  const scope = { ...props, webBase: props.webBase ?? frameBase };
  const reported = record.reporters.some(({ id }) => id === viewerId);
  const inheritedOperations = useContext(FileOperations);
  const operations = useFileOperations();
  const { observeReport, reportOperation } = inheritedOperations ?? operations;
  const reportKey = viewStateKey(
    "report-link",
    namespaceId,
    spaceId,
    record.id,
    record.version,
    viewerId,
  );
  const routeAdmitted =
    isReleased("space_pages", navigation.released) &&
    Boolean(fileSource(scope, record.recordHref));
  const admitted = routeAdmitted && !!record.id;
  useLayoutEffect(() => {
    if (admitted && !props.offline)
      observeReport(reportKey, reported, props.reportRead);
  }, [
    admitted,
    observeReport,
    props.offline,
    props.reportRead,
    reportKey,
    reported,
  ]);
  if (!admitted)
    return routeAdmitted && props.offline ? (
      <AddressStateView
        state="offline"
        phone={props.phone}
        headingLevel={props.headingLevel}
        onRetry={props.onRetry}
      />
    ) : (
      <AddressStateView
        state="unknown"
        phone={props.phone}
        headingLevel={props.headingLevel}
      />
    );
  return (
    <LinkCard
      key={sceneScopeKey(scope, record.id) + ":" + String(record.version)}
      {...scope}
      reported={reported}
      submission={reportOperation(reportKey, reported)}
      onRefreshReport={props.onCheckReport}
    />
  );
}

function LinkCard({
  namespace,
  spaceId,
  webBase,
  navigation,
  submission,
  reported,
  onRefreshReport,
  record,
  phone,
  panel,
  headingLevel,
  pin: offeredPin,
  hideFrameNotices,
  hideBack,
  spaceBanner,
  fileContext,
  offline,
  mayReport,
  namespaceId,
  viewerId,
  onReport,
  onNavigate: navigate,
  onRetry,
}: LinkCardViewProps & {
  webBase: string;
  reported: boolean;
  submission: ReturnType<ReturnType<typeof useFileOperations>["operation"]>;
  onRefreshReport?: () => void;
}) {
  const t = useTranslations();
  const format = useFormats();
  const check = record.check;
  const onNavigate = navigation.onNavigate ?? navigate;
  const canWrite =
    navigation.permissions?.has("write_content") === true && !offline;
  const canLead =
    navigation.spaces?.some(({ id, lead }) => id === spaceId && lead) === true;
  const pin = readerPin(
    isReleased("pins", navigation.released) ? offeredPin : undefined,
    canWrite && canLead,
  );
  const taskHref = allowedRouteHref(
    webBase,
    navigation,
    record.task.href,
    ["task", "task_link"],
    { spaceId },
  );
  const goalHref = allowedRouteHref(
    webBase,
    navigation,
    fileContext?.goal?.href,
    ["goal", "goal_link"],
    { spaceId },
  );
  const checkHref = allowedRouteHref(
    webBase,
    navigation,
    check?.href,
    ["goal", "goal_link"],
    { spaceId },
  );
  const href = allowedSourceHref(webBase, navigation, record.href, undefined, {
    spaceId,
  });
  const asLink = (target: string | undefined, title: string) =>
    target ? (
      <Link
        href={target}
        onClick={(event) => {
          followRouteLink(event, target, onNavigate);
        }}
      >
        {title}
      </Link>
    ) : (
      title
    );
  const [manualCopy, setManualCopy] = useState(false);
  const [manualLinkAttempt, setManualLinkAttempt] = useState(0);
  const [showCopy, setShowCopy] = useState(false);
  const sampleText = record.sampleCopy.join("\n").trim();
  const [reportStatus, setReportStatus] = useState<"reported" | "withdrew">();
  const [copyStatus, setCopyStatus] = useState(false);
  const closePanel = useSidePanelClose();
  const pinMore = phone ? pin : undefined;
  const moreButton = useRef<HTMLButtonElement>(null);
  const withPinOrigin = usePinUndoOrigin(moreButton);
  const moreTrigger = (
    <IconButton
      ref={moreButton}
      icon={Ellipsis}
      label={t("web.files.linkCard.moreLinkActions")}
    />
  );

  function copyLink() {
    if (!href) return;
    void copyText(href).then(
      () => {
        setManualCopy(false);
        setCopyStatus(true);
      },
      () => {
        setManualLinkAttempt((attempt) => attempt + 1);
        setManualCopy(true);
        setCopyStatus(false);
      },
    );
  }

  const open = href && (
    <Button
      key="open"
      size="page-action"
      variant="primary"
      data-dialog-submit=""
      trailingIcon={ExternalLink}
      render={<a href={href} target="_blank" rel="noopener noreferrer" />}
    >
      {record.source
        ? t("web.files.linkCard.openInSource", { source: record.source })
        : t("web.files.linkCard.open")}
      <VisuallyHidden> {t("web.files.linkCard.opensNewTab")}</VisuallyHidden>
    </Button>
  );
  const report = mayReport && !offline && (
    <Button
      key="report"
      size="page-action"
      variant="secondary"
      disabled={submission.pending}
      focusableWhenDisabled
      onClick={() => {
        submission.submit(async () => {
          const result = await onReport(!reported, {
            namespace,
            namespaceId,
            spaceId,
            viewerId,
            recordId: record.id,
            version: record.version,
          });
          if (result?.kind === "refused")
            return {
              kind: "refused",
              message: result.message,
            };
          if (result) return { kind: result.kind, message: result.message };
          setReportStatus(reported ? "withdrew" : "reported");
        });
      }}
    >
      {reported
        ? t("web.files.linkCard.withdrawReport")
        : t("web.files.linkCard.cantOpen")}
    </Button>
  );
  const changePin = pinMore?.onTargetChange;
  const more = pinMore ? (
    <PinMoreSheet
      key={record.href}
      {...pinMore}
      onTargetChange={
        changePin
          ? (...change) => withPinOrigin(() => changePin(...change))
          : undefined
      }
      trigger={moreTrigger}
      actions={
        href ? (
          <PhoneSheetAction icon={Copy} onClick={copyLink}>
            {t("web.files.linkCard.copyLink")}
          </PhoneSheetAction>
        ) : null
      }
    />
  ) : href || (!phone && pin) ? (
    <Menu presentation={phone ? "sheet" : "popover"}>
      <MenuTrigger render={moreTrigger} />
      <MenuContent aria-label={t("web.files.linkCard.linkActions")}>
        {!phone && pin && (
          <PinMenuItems
            targets={pin.targets}
            origin={moreButton}
            onTargetChange={
              pin.onTargetChange
                ? (...change) =>
                    withPinOrigin(() => pin.onTargetChange?.(...change))
                : undefined
            }
          />
        )}
        {href && (
          <MenuItem value="copy" onSelect={copyLink}>
            {t("web.files.linkCard.copyLink")}
          </MenuItem>
        )}
      </MenuContent>
    </Menu>
  ) : null;
  const backLabel =
    fileContext?.backLabel ??
    (fileContext || !record.task.title
      ? t("web.files.linkCard.backToFiles")
      : record.task.title);
  const ask = record.sponsor && !record.sponsorFormer;
  const otherReporters = record.reporters.filter(({ id }) => id !== viewerId);
  const workWarning = fileContext?.workState && (
    <Notice className={css.warning} tone="warning" variant="tinted">
      {fileContext.workState}
    </Notice>
  );
  const warning = record.reporters.length > 0 && (
    <Notice
      className={css.warning}
      tone="warning"
      variant="tinted"
      icon={Link2Off}
    >
      <div className={css.warningBody}>
        <div className={[css.byline, css.reportHead].join(" ")}>
          {record.reporters.map(({ id, name }) => (
            <Face key={id} name={name} size="sm" />
          ))}
          <strong>
            {reported && !otherReporters.length
              ? t("web.files.linkCard.cantOpenYou")
              : t.rich("web.files.linkCard.cantOpenNotice", {
                  reporters: () =>
                    format.list(
                      [
                        ...otherReporters.map(({ id, name, former }) => (
                          <bdi key={id}>
                            {linkReportDisplayName(t, { name, former })}
                          </bdi>
                        )),
                        ...(reported
                          ? [t("web.files.linkCard.reporterYou")]
                          : []),
                      ],
                      "and",
                    ),
                })}
          </strong>
        </div>
        {record.reportedOn && (
          <bdi className={css.reportDate}>{record.reportedOn}</bdi>
        )}
        {ask && (
          <div className={[css.muted, css.reportAsk].join(" ")}>
            {t.rich("web.files.linkCard.askFor", {
              name: record.sponsor,
              v: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </div>
        )}
      </div>
    </Notice>
  );
  const summary = record.summary && (
    <div>
      <div className={[css.byline, css.summaryByline].join(" ")}>
        {record.author.name &&
          (record.author.agent === false ? (
            <Face size="sm" name={record.author.name} />
          ) : (
            <SheetAgentMark actor={record.author} />
          ))}
        <strong>
          {record.author.name
            ? t.rich("web.files.linkCard.agentSummary", {
                name: record.author.name,
                v: (chunks) => <bdi>{chunks}</bdi>,
              })
            : t("web.files.linkCard.summary")}
        </strong>
        <span className={css.muted}>
          {record.sponsor
            ? t.rich("web.files.linkCard.forSponsorOnDate", {
                sponsor: personLabel(t, {
                  name: record.sponsor,
                  former: record.sponsorFormer,
                }),
                date: keepTogether(record.date),
                v: (chunks) => <bdi>{chunks}</bdi>,
              })
            : record.date}
        </span>
      </div>
      <div className={css.summaryQuote}>
        {t.rich("web.files.linkCard.summaryQuote", {
          quote: () => <bdi>{record.summary}</bdi>,
        })}
      </div>
    </div>
  );
  const status = record.status && (
    <span data-stale={record.statusStale || undefined} className={css.status}>
      {record.statusStale && <Icon icon={Clock} />}
      {record.statusAge
        ? t("web.files.linkCard.statusWithAge", {
            status: record.status,
            age: record.statusAge,
          })
        : record.status}
    </span>
  );
  const statusValue =
    record.statusExact && record.statusAt && status ? (
      <Tooltip type="description" toggleable>
        <TooltipTrigger
          render={<time tabIndex={0} dateTime={record.statusAt} />}
        >
          {status}
        </TooltipTrigger>
        <TooltipContent>{record.statusExact}</TooltipContent>
      </Tooltip>
    ) : (
      status
    );
  const facts = [
    {
      label: t("web.files.linkCard.access"),
      value:
        !(warning && ask) &&
        (record.access && record.accessKind !== "unknown"
          ? record.access
          : ask &&
            t.rich("web.files.linkCard.accessAsk", {
              name: record.sponsor,
              v: (chunks) => <bdi>{chunks}</bdi>,
            })),
    },
    {
      label: t("web.files.linkCard.version"),
      value: record.live && t("web.files.linkCard.liveLink"),
    },
    { label: t("web.files.linkCard.status"), value: statusValue },
  ];
  const versions =
    record.task.title ||
    record.recordedAt ||
    record.versionLabel ||
    record.live ||
    (fileContext?.versions.length ?? 0) > 1
      ? fileContext?.versions
      : undefined;
  const details = [
    {
      label: t("web.files.linkCard.task"),
      value: asLink(taskHref, record.task.title),
    },
    {
      label: t("web.files.linkCard.goal"),
      value: fileContext?.goal && asLink(goalHref, fileContext.goal.title),
    },
    {
      label: t("web.files.linkCard.backs"),
      value: check && asLink(checkHref, check.title),
    },
    { label: t("web.files.linkCard.role"), value: fileContext?.role },
    {
      label: t("web.files.linkCard.versions"),
      value:
        record.versionLabel || versions?.length ? (
          <span className={css.versionLinks}>
            {record.versionLabel}
            {versions?.map(({ number, label, onOpen }) => (
              <Link
                key={number}
                render={<button type="button" />}
                onClick={onOpen}
              >
                {label}
              </Link>
            ))}
          </span>
        ) : undefined,
    },
    { label: t("web.files.linkCard.recordedAt"), value: record.recordedAt },
    { label: t("web.files.linkCard.savedCopy"), value: record.copyAt },
    { label: t("web.files.linkCard.statusChecked"), value: record.statusExact },
  ];
  const back = (phone || !hideBack) &&
    (closePanel || fileContext || taskHref) && (
      <Button
        variant="ghost"
        size={phone ? "touch" : "sm"}
        leadingIcon={ArrowLeft}
        aria-label={backLabel}
        onClick={closePanel ?? fileContext?.onBack}
        render={
          !closePanel && !fileContext && taskHref ? (
            <a
              href={taskHref}
              onClick={(event) => {
                followRouteLink(event, taskHref, onNavigate);
              }}
            />
          ) : undefined
        }
      >
        {!phone && backLabel}
      </Button>
    );
  const longCopy = record.sampleCopy.length > 4 || sampleText.length > 420;
  return (
    <StagedSheet
      title={record.title}
      phone={phone}
      panel={panel}
      headingLevel={headingLevel}
      back={back || undefined}
      toolbar={more}
      end={record.source && record.kind ? record.host : undefined}
      warning={
        <>
          {workWarning}
          {warning}
        </>
      }
      glyph={
        record.source && record.kind ? (
          <LinkGlyph href={record.href} />
        ) : (
          <Icon icon={LinkIcon} />
        )
      }
      meta={
        record.source && record.kind ? (
          t("web.files.linkCard.sourceKind", {
            source: record.source,
            kind: record.kind,
          })
        ) : (
          <bdi className={css.metaValue}>{record.host}</bdi>
        )
      }
      primary={open}
      secondary={report}
      facts={facts}
      details={
        details.some(({ value }) => Boolean(value)) && (
          <>
            {phone && workWarning}
            <SheetFacts facts={details} />
          </>
        )
      }
      banner={
        <>
          {!hideFrameNotices && spaceBanner}
          {offline ? (
            <OfflineNotice onRetry={onRetry} />
          ) : (
            !hideFrameNotices && !(panel && !phone) && <FrameOfflineNotice />
          )}
          <VisuallyHidden role="status">
            {copyStatus && t("web.files.linkCard.linkCopied")}
          </VisuallyHidden>
          <VisuallyHidden role="status">
            {reportStatus === "withdrew"
              ? t("web.files.linkCard.withdrewReport")
              : reportStatus === "reported"
                ? ask
                  ? t("web.files.linkCard.reportedAnnouncement", {
                      title: `⁨${record.title}⁩`,
                      person: personLabel(t, {
                        name: record.sponsor,
                        former: record.sponsorFormer,
                      }),
                    })
                  : t("web.files.linkCard.reportedWithoutSponsor")
                : ""}
          </VisuallyHidden>
          {href && manualCopy && (
            <ManualCopy
              key={manualLinkAttempt}
              value={href}
              label={t("web.files.linkCard.manualCopyLabel")}
            />
          )}
          <OutcomeRefresh.Provider value={onRefreshReport ?? null}>
            <OutcomeLine outcome={submission.outcome} />
          </OutcomeRefresh.Provider>
        </>
      }
    >
      {sampleText || summary ? (
        <div className={css.well}>
          {sampleText ? (
            <>
              <div className={css.meta}>
                {record.copyDate
                  ? t("web.files.linkCard.savedCopyOn", {
                      date: record.copyDate,
                    })
                  : t("web.files.linkCard.savedCopy")}
                {longCopy && (
                  <bdi className={css.metaEnd}>
                    {t("web.files.linkCard.copyLines", {
                      count: record.sampleCopy.length,
                    })}
                  </bdi>
                )}
              </div>
              <p
                className={css.copy}
                data-clipped={(longCopy && !showCopy) || undefined}
                dir="auto"
              >
                {sampleText}
              </p>
              {longCopy && (
                <Link
                  render={<button type="button" />}
                  className={css.copyToggle}
                  aria-expanded={showCopy}
                  onClick={() => {
                    setShowCopy(!showCopy);
                  }}
                >
                  {showCopy
                    ? t("web.files.linkCard.showLess")
                    : t("web.files.linkCard.showAll")}
                  <Icon icon={ChevronDown} />
                </Link>
              )}
            </>
          ) : (
            summary
          )}
        </div>
      ) : (
        !record.status && (
          <p className={[css.well, css.emptyWell].join(" ")}>
            {t("web.files.linkCard.nothingRecorded")}
          </p>
        )
      )}
      {!sampleText && summary && (
        <small className={css.readingNote}>
          {t("web.files.linkCard.noSavedCopy")}
        </small>
      )}
      {sampleText && summary}
    </StagedSheet>
  );
}
