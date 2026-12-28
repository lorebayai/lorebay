"use client";

import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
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
import { CapabilityLine } from "@lorebay/ui/capability-line";
import { Card } from "@lorebay/ui/card";
import { CopyButton } from "@lorebay/ui/copy-button";
import { DialogFooter } from "@lorebay/ui/dialog";
import {
  FileThumbnail,
  type FileThumbnailPreview,
} from "@lorebay/ui/file-thumbnail";
import { Icon } from "@lorebay/ui/icon";
import { IconButton } from "@lorebay/ui/icon-button";
import { Link } from "@lorebay/ui/link";
import { LinkGlyph } from "@lorebay/ui/link-card";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { PhoneSheetAction } from "@lorebay/ui/phone-sheet";
import {
  PinIconButton,
  PinMoreSheet,
  type RecordPinControls,
  readerPin,
} from "@lorebay/ui/pin-button";
import { Agent, Face, Header, Modal } from "@lorebay/ui/space-list";
import { Tray, TrayHeader } from "@lorebay/ui/tray";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { usePinUndoOrigin } from "../../../../shell/pin-undo";
import { OfflineNotice } from "../../../../shell/state-view";
import { FrameOfflineNotice } from "../../../../shell/frame-offline-notice";
import {
  ArrowLeft,
  ChevronRight,
  Copy,
  Ellipsis,
  ExternalLink,
} from "lucide-react";
import {
  Fragment,
  useContext,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { keepTogether } from "../../space-words";
import type { FileActor } from "../file-view/file-record";
import fileStyles from "./link-card-file-context.module.css";
import css from "./link-card-view.module.css";

export interface LinkReporter {
  id: string;
  name: string;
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
  date: string;
  summary: string;
  live?: boolean;
  versionLabel?: string;
  status: string;
  statusAge?: string;
  access: string;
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
  hideTitle?: boolean;
  hideBack?: boolean;
  spaceBanner?: ReactNode;
  fileContext?: {
    metadata: string;
    preview?: FileThumbnailPreview;
    backLabel?: string;
    onBack: () => void;
    role?: string;
    goal?: { title: string; href: string };
    versions: readonly { number: number; label: string; onOpen: () => void }[];
  };
  offline?: boolean;
  mayReport?: boolean;
  namespaceId?: string;
  viewer: string;
  viewerId?: string;
  onReport: (
    reported: boolean,
    subject: FileActionSubject,
  ) => FileActionResult | Promise<FileActionResult>;
  onNavigate?: (href: string) => void;
  onRetry: () => void;
}

export function LinkCardView(props: LinkCardViewProps) {
  const frameBase = useContext(FrameWebBase);
  const {
    namespace,
    namespaceId,
    spaceId,
    navigation,
    record,
    viewer,
    viewerId,
  } = props;
  const scope = { ...props, webBase: props.webBase ?? frameBase };
  const orgId = namespaceId ?? navigation.namespaceId ?? namespace;
  const personId = viewerId ?? viewer;
  const reported = record.reporters.some(({ id }) => id === personId);
  const inheritedOperations = useContext(FileOperations);
  const operations = useFileOperations();
  const { observeReport, reportOperation } = inheritedOperations ?? operations;
  const reportKey = viewStateKey(
    "report-link",
    orgId,
    spaceId,
    record.id,
    record.version,
    personId,
  );
  const routeAdmitted =
    isReleased("space_pages", navigation.released) &&
    Boolean(fileSource(scope, record.recordHref));
  const admitted = routeAdmitted && !!record.id;
  useLayoutEffect(() => {
    if (admitted && !props.offline) observeReport(reportKey, reported);
  }, [admitted, observeReport, props.offline, reportKey, reported]);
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
      submission={reportOperation(reportKey, reported)}
    />
  );
}

function LinkCard({
  namespace,
  spaceId,
  webBase,
  navigation,
  submission,
  record,
  phone,
  panel,
  headingLevel,
  pin: offeredPin,
  hideTitle,
  hideBack,
  spaceBanner,
  fileContext,
  offline,
  mayReport,
  namespaceId,
  viewer,
  viewerId,
  onReport,
  onNavigate: navigate,
  onRetry,
}: LinkCardViewProps & {
  webBase: string;
  submission: ReturnType<ReturnType<typeof useFileOperations>["operation"]>;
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
  const [manualTextAttempt, setManualTextAttempt] = useState(0);
  const [showCopy, setShowCopy] = useState(false);
  const [manualText, setManualText] = useState<{
    recordHref: string;
    version: number;
    value: string;
  }>();
  const sampleText = record.sampleCopy.join("\n");
  const [reportStatus, setReportStatus] = useState<"reported" | "withdrew">();
  const [copyStatus, setCopyStatus] = useState(false);
  const orgId = namespaceId ?? navigation.namespaceId ?? namespace;
  const personId = viewerId ?? viewer;
  const reported = record.reporters.some(({ id }) => id === personId);
  const size = phone ? "touch" : "lg";
  const actionSize = phone ? "page-action" : size;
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
      size={actionSize}
      variant="primary"
      data-dialog-submit=""
      trailingIcon={ExternalLink}
      render={<a href={href} target="_blank" rel="noopener noreferrer" />}
    >
      {record.source
        ? t("web.files.linkCard.openIn", { source: record.source })
        : t("web.files.linkCard.openLink")}
      <VisuallyHidden> {t("web.files.linkCard.opensNewTab")}</VisuallyHidden>
    </Button>
  );
  const report = mayReport && !offline && (
    <Button
      key="report"
      size={actionSize}
      variant="secondary"
      aria-pressed={reported}
      disabled={submission.pending}
      onClick={() => {
        submission.submit(async () => {
          const result = await onReport(!reported, {
            namespace,
            namespaceId: orgId,
            spaceId,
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
  ) : href ? (
    <Menu presentation={phone ? "sheet" : "popover"}>
      <MenuTrigger render={moreTrigger} />
      <MenuContent aria-label={t("web.files.linkCard.linkActions")}>
        <MenuItem value="copy" onSelect={copyLink}>
          {t("web.files.linkCard.copyLink")}
        </MenuItem>
      </MenuContent>
    </Menu>
  ) : null;
  return (
    <article
      className={[css.root, fileContext && fileStyles.record]
        .filter(Boolean)
        .join(" ")}
      data-phone={phone || undefined}
      data-panel={panel || undefined}
      data-page-column={panel ? undefined : "link"}
    >
      {!hideTitle && (
        <Header
          title={record.title}
          headingLevel={headingLevel}
          detail={
            fileContext?.metadata &&
            fileContext.metadata.trim() !== record.title.trim()
              ? fileContext.metadata
              : undefined
          }
          actions={!phone && pin ? <PinIconButton {...pin} /> : undefined}
          menu={more}
        />
      )}
      {!hideTitle && spaceBanner}
      {offline ? (
        <OfflineNotice onRetry={onRetry} />
      ) : (
        !hideTitle && !(panel && !phone) && <FrameOfflineNotice />
      )}
      {fileContext && hideTitle && (
        <p className={css.panelMeta}>{fileContext.metadata}</p>
      )}
      {((!hideBack && (fileContext || taskHref)) || (hideTitle && more)) && (
        <div className={css.toolbar}>
          {!hideBack && (fileContext || taskHref) && (
            <Button
              size={size}
              variant="ghost"
              leadingIcon={ArrowLeft}
              render={
                !fileContext && taskHref ? (
                  <a
                    href={taskHref}
                    onClick={(event) => {
                      followRouteLink(event, taskHref, onNavigate);
                    }}
                  />
                ) : undefined
              }
              onClick={fileContext?.onBack}
            >
              {fileContext
                ? (fileContext.backLabel ?? t("web.files.linkCard.backToFiles"))
                : record.task.title}
            </Button>
          )}
          {hideTitle && more && (
            <div className={css.toolbarActions}>{more}</div>
          )}
        </div>
      )}
      <VisuallyHidden role="status">
        {copyStatus ? t("web.files.linkCard.linkCopied") : ""}
      </VisuallyHidden>
      {href && manualCopy && (
        <ManualCopy
          key={manualLinkAttempt}
          value={href}
          label={t("web.files.linkCard.manualCopyLabel")}
        />
      )}
      {isReleased("previews", navigation.released) && fileContext?.preview && (
        <Card className={fileStyles.preview}>
          <span className={fileStyles.thumbnail}>
            <FileThumbnail fit="wide" preview={fileContext.preview} />
          </span>
          {record.source && <strong>{record.source}</strong>}
          {record.access && <span>{record.access}</span>}
          <CapabilityLine cause="unsupported">
            {t("web.files.linkCard.noPreview", { brand: t("brand") })}
          </CapabilityLine>
        </Card>
      )}
      <Tray
        className={css.link}
        aria-label={t("web.files.linkCard.recordedLink")}
      >
        <TrayHeader
          mark={<LinkGlyph href={record.href} />}
          heading={
            <div className={css.linkSource}>
              {(record.source || record.kind) && (
                <span>
                  {[record.source, record.kind].filter(Boolean).join(" · ")}
                </span>
              )}
              <span className={css.linkHost}>
                {record.host.split(/(?<=\.)/u).map((part, index) => (
                  <Fragment key={part}>
                    {index > 0 && <wbr />}
                    {part}
                  </Fragment>
                ))}
              </span>
            </div>
          }
        />
        <Card>
          <dl className={css.linkFacts}>
            <div>
              <dt>{t("web.files.linkCard.recordedBy")}</dt>
              <dd className={css.recordedBy}>
                <Agent {...record.author} small label />
                <span className={css.identity}>
                  <Face name={record.sponsor} size="sm" />
                  <span>
                    {t.rich("web.files.linkCard.forSponsorOnDate", {
                      sponsor: record.sponsor,
                      date: keepTogether(record.date),
                      v: (chunks) => <bdi>{chunks}</bdi>,
                    })}
                  </span>
                </span>
              </dd>
            </div>
            {record.summary && (
              <div>
                <dt>
                  {t.rich("web.files.linkCard.agentSummary", {
                    name: record.author.name,
                    v: (chunks) => <bdi>{chunks}</bdi>,
                  })}
                </dt>
                <dd>
                  <blockquote>
                    “<bdi>{record.summary}</bdi>”
                  </blockquote>
                </dd>
              </div>
            )}
            {(record.live ||
              record.versionLabel ||
              record.sampleCopy.length > 0) && (
              <div>
                <dt>{t("web.files.linkCard.version")}</dt>
                <dd>
                  {record.live ? (
                    <span>{t("web.files.linkCard.liveLink")}</span>
                  ) : record.versionLabel ? (
                    <span>{record.versionLabel}</span>
                  ) : null}
                  {record.sampleCopy.length > 0 && (
                    <Link
                      className={css.linkCopy}
                      render={<button type="button" />}
                      onClick={() => {
                        setShowCopy(true);
                      }}
                    >
                      {t("web.files.linkCard.copyAsOf", { date: record.date })}
                      <Icon icon={ChevronRight} />
                    </Link>
                  )}
                </dd>
              </div>
            )}
            {record.status && (
              <div>
                <dt>{t("web.files.linkCard.status")}</dt>
                <dd>
                  {record.status}
                  {record.statusAge && (
                    <span className={css.linkAge}> ({record.statusAge})</span>
                  )}
                </dd>
              </div>
            )}
            {record.access && (
              <div>
                <dt>{t("web.files.linkCard.access")}</dt>
                <dd>{record.access}</dd>
              </div>
            )}
            {fileContext?.role && (
              <div>
                <dt>{t("web.files.linkCard.role")}</dt>
                <dd>{fileContext.role}</dd>
              </div>
            )}
            {fileContext?.goal && (
              <div>
                <dt>{t("web.files.linkCard.goal")}</dt>
                <dd>{asLink(goalHref, fileContext.goal.title)}</dd>
              </div>
            )}
            {fileContext && (
              <div>
                <dt>{t("web.files.linkCard.task")}</dt>
                <dd>{asLink(taskHref, record.task.title)}</dd>
              </div>
            )}
            {fileContext && fileContext.versions.length > 0 && (
              <div>
                <dt>{t("web.files.linkCard.versions")}</dt>
                <dd>
                  {fileContext.versions.map(({ number, label, onOpen }) => (
                    <Button
                      key={number}
                      variant="ghost"
                      size="page-action"
                      onClick={onOpen}
                    >
                      {label}
                    </Button>
                  ))}
                </dd>
              </div>
            )}
            {check && (
              <div>
                <dt>{t("web.files.linkCard.backs")}</dt>
                <dd>{asLink(checkHref, check.title)}</dd>
              </div>
            )}
          </dl>
          <VisuallyHidden role="status">
            {reportStatus === "withdrew"
              ? t("web.files.linkCard.withdrewReport")
              : reportStatus === "reported"
                ? t("web.files.linkCard.reportedAnnouncement", {
                    title: `\u2068${record.title}\u2069`,
                    person: `\u2068${String(record.sponsor.split(" ")[0])}\u2069`,
                  })
                : ""}
          </VisuallyHidden>
          <OutcomeLine outcome={submission.outcome} />
          {record.reporters.length > 0 && (
            <div className={css.linkReports}>
              <div className={css.reportFaces}>
                {record.reporters.map(({ id, name }) => (
                  <Face key={id} name={name} size="sm" />
                ))}
              </div>
              <p>
                {t.rich("web.files.linkCard.cantOpenNotice", {
                  reporters: () =>
                    format.list(
                      record.reporters.map(({ id, name }) => (
                        <bdi key={id}>{name.split(" ")[0] ?? name}</bdi>
                      )),
                      "and",
                    ),
                  when: record.reportedOn ?? t("web.files.linkCard.today"),
                })}
              </p>
            </div>
          )}
          {!fileContext?.preview && (
            <CapabilityLine cause="unsupported" className={css.linkLocation}>
              {record.source
                ? t("web.files.linkCard.livesIn", {
                    source: record.source,
                    brand: t("brand"),
                  })
                : t("web.files.linkCard.noPreview", { brand: t("brand") })}
            </CapabilityLine>
          )}
          {!phone && (report || open) && (
            <DialogFooter className={css.linkActions} data-ends-as-dialog="">
              {report}
              {open}
            </DialogFooter>
          )}
        </Card>
      </Tray>
      {phone && (report || open) && (
        <div className={css.phoneDock}>
          <DialogFooter className={css.linkActions} data-ends-as-dialog="">
            {report}
            {open}
          </DialogFooter>
        </div>
      )}
      {showCopy && (
        <Modal
          phone={phone}
          scrollBody
          title={record.title}
          description={t("web.files.linkCard.copyAsOf", { date: record.date })}
          onClose={() => {
            setShowCopy(false);
            setManualText(undefined);
          }}
          action={
            <>
              <CopyButton
                size={size}
                text={sampleText}
                label={t("web.files.linkCard.copyText")}
                failedLabel={t("web.files.linkCard.tryAgain")}
                failureAnnouncement=""
                onResult={(result) => {
                  if (result === "failed")
                    setManualTextAttempt((attempt) => attempt + 1);
                  setManualText(
                    result === "failed"
                      ? {
                          recordHref: record.recordHref,
                          version: record.version,
                          value: sampleText,
                        }
                      : undefined,
                  );
                }}
              />
              <Button
                size={size}
                onClick={() => {
                  setShowCopy(false);
                  setManualText(undefined);
                }}
              >
                {t("web.files.linkCard.done")}
              </Button>
            </>
          }
        >
          {manualText?.recordHref === record.recordHref &&
            manualText.version === record.version &&
            manualText.value === sampleText && (
              <ManualCopy
                key={manualTextAttempt}
                value={manualText.value}
                label={t("web.files.linkCard.manualTextLabel")}
              />
            )}
          <ul className={css.deleteFacts}>
            {record.sampleCopy.map((line) => (
              <li key={line}>{line}</li>
            ))}
          </ul>
        </Modal>
      )}
    </article>
  );
}
