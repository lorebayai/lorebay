"use client";

import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import { personLabel } from "@lorebay/ui/person-label";
import { isReleased } from "../../../../capabilities";
import {
  FrameWebBase,
  PhoneWorkspaceFooter,
} from "../../../../shell/app-frame";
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
import { Card } from "@lorebay/ui/card";
import { CopyButton } from "@lorebay/ui/copy-button";
import { DialogFooter } from "@lorebay/ui/dialog";
import {
  FileThumbnail,
  type FileThumbnailPreview,
} from "@lorebay/ui/file-thumbnail";
import { FoldRow } from "@lorebay/ui/fold-row";
import { Icon } from "@lorebay/ui/icon";
import { IconButton } from "@lorebay/ui/icon-button";
import { Link } from "@lorebay/ui/link";
import { LinkGlyph } from "@lorebay/ui/link-card";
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
import { Agent, Dock, Face, Modal } from "@lorebay/ui/space-list";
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
  namespaceId: string;
  viewer: string;
  viewerId: string;
  onReport: (
    reported: boolean,
    subject: FileActionSubject,
  ) => FileActionResult | Promise<FileActionResult>;
  onCheckReport?: () => boolean | Promise<boolean>;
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
  const { observeReport, clearUnknownReport, reportOperation } =
    inheritedOperations ?? operations;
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
      onRefreshReport={
        props.onCheckReport
          ? () => {
              void Promise.resolve(props.onCheckReport?.()).then((checked) => {
                if (checked) clearUnknownReport(reportKey);
              });
            }
          : undefined
      }
    />
  );
}

function LinkCard({
  namespace,
  spaceId,
  webBase,
  navigation,
  submission,
  onRefreshReport,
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
  viewerId,
  onReport,
  onNavigate: navigate,
  onRetry,
}: LinkCardViewProps & {
  webBase: string;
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
  const [wide, setWide] = useState(false);
  const rootRef = useRef<HTMLElement>(null);
  const closePanel = useSidePanelClose();
  useLayoutEffect(() => {
    const element = rootRef.current;
    if (!element || phone || panel) {
      setWide(false);
      return;
    }
    const measure = () => {
      setWide(element.clientWidth >= 1000);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, [phone, panel]);
  const reported = record.reporters.some(({ id }) => id === viewerId);
  const size = phone ? "touch" : "lg";
  const actionSize = phone ? "page-action" : "sm";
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
      {t("web.files.linkCard.open")}
      <VisuallyHidden> {t("web.files.linkCard.opensNewTab")}</VisuallyHidden>
    </Button>
  );
  const report = mayReport && !offline && (
    <Button
      key="report"
      size={actionSize}
      variant="ghost"
      aria-pressed={reported}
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
  const backLabel = fileContext
    ? (fileContext.backLabel ?? t("web.files.linkCard.backToFiles"))
    : record.task.title;
  const showAccess =
    Boolean(record.access) &&
    record.accessKind !== "space" &&
    record.accessKind !== "org";
  const factsBlock = (
    <dl className={css.linkFacts}>
      <div>
        <dt>{t("web.files.linkCard.recordedBy")}</dt>
        <dd className={css.recordedBy}>
          <Agent {...record.author} small label />
          <span className={css.identity}>
            <Face name={record.sponsor} size="sm" />
            <span>
              {t.rich("web.files.linkCard.forSponsorOnDate", {
                sponsor: personLabel(t, {
                  name: record.sponsor,
                  former: record.sponsorFormer,
                }),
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
      {(record.live || record.versionLabel || record.sampleCopy.length > 0) && (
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
              <Link
                key={number}
                className={css.linkCopy}
                render={<button type="button" />}
                onClick={onOpen}
              >
                {label}
              </Link>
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
  );
  return (
    <article
      ref={rootRef}
      className={[css.root, fileContext && fileStyles.record]
        .filter(Boolean)
        .join(" ")}
      data-phone={phone || undefined}
      data-panel={panel || undefined}
      data-wide={wide || undefined}
    >
      <div className={css.inner}>
        {!hideTitle && phone && (
          <div className={css.phoneHeaderRow} data-phone-header="">
            {closePanel ? (
              <button
                type="button"
                className={css.phoneBack}
                aria-label={backLabel}
                onClick={closePanel}
              >
                <Icon icon={ArrowLeft} />
              </button>
            ) : !fileContext && taskHref ? (
              <a
                className={css.phoneBack}
                href={taskHref}
                aria-label={backLabel}
                onClick={(event) => {
                  followRouteLink(event, taskHref, onNavigate);
                }}
              >
                <Icon icon={ArrowLeft} />
              </a>
            ) : (
              <button
                type="button"
                className={css.phoneBack}
                aria-label={backLabel}
                onClick={fileContext?.onBack}
              >
                <Icon icon={ArrowLeft} />
              </button>
            )}
            {headingLevel === 2 ? (
              <h2 className={css.phoneHeaderTitle}>{record.title}</h2>
            ) : (
              <h1 className={css.phoneHeaderTitle}>{record.title}</h1>
            )}
            {more}
          </div>
        )}
        {!hideTitle && !phone && (
          <div className={css.topBar}>
            {!hideBack && (fileContext || taskHref) && (
              <div>
                <Button
                  size="sm"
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
                  {backLabel}
                </Button>
              </div>
            )}
            <div className={css.barRow}>
              {headingLevel === 2 ? (
                <h2 className={css.pageTitle}>{record.title}</h2>
              ) : (
                <h1 className={css.pageTitle}>{record.title}</h1>
              )}
              {more}
            </div>
          </div>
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
        {hideTitle && more && (
          <div className={css.toolbar}>
            <div className={css.toolbarActions}>{more}</div>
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
        <div className={css.layout}>
          <div className={css.mainColumn}>
            {isReleased("previews", navigation.released) &&
              fileContext?.preview && (
                <Card className={fileStyles.preview}>
                  <span className={fileStyles.thumbnail}>
                    <FileThumbnail fit="wide" preview={fileContext.preview} />
                  </span>
                </Card>
              )}
            <Tray
              className={css.link}
              aria-label={t("web.files.linkCard.recordedLink")}
            >
              <TrayHeader
                mark={<LinkGlyph href={record.href} />}
                heading={
                  <p className={css.opensLine}>
                    {t("web.files.linkCard.opensIn", {
                      where: record.source || record.host,
                    })}
                  </p>
                }
              />
              <div className={css.primaryCard}>
                {showAccess && (
                  <p className={css.accessLine}>{record.access}</p>
                )}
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
                {onRefreshReport ? (
                  <OutcomeRefresh.Provider value={onRefreshReport}>
                    <OutcomeLine outcome={submission.outcome} />
                  </OutcomeRefresh.Provider>
                ) : (
                  <OutcomeLine outcome={submission.outcome} />
                )}
                {record.reporters.length > 0 && (
                  <div className={css.linkReports}>
                    <div className={css.reportFaces}>
                      {record.reporters.map(({ id, name }) => (
                        <Face key={id} name={name} size="sm" />
                      ))}
                    </div>
                    <p>
                      {t.rich(
                        record.reporters.length > 1
                          ? "web.files.linkCard.cantOpenNoticeMultiple"
                          : "web.files.linkCard.cantOpenNotice",
                        {
                          reporters: () =>
                            format.list(
                              record.reporters.map(({ id, name, former }) => (
                                <bdi key={id}>
                                  {former
                                    ? personLabel(t, { name, former })
                                    : name === "a former member"
                                      ? name
                                      : (name.split(" ")[0] ?? name)}
                                </bdi>
                              )),
                              "and",
                            ),
                          when:
                            record.reportedOn ?? t("web.files.linkCard.today"),
                        },
                      )}
                    </p>
                    {record.sponsor && !record.sponsorFormer && (
                      <p className={css.askLine}>
                        {t.rich("web.files.linkCard.askFor", {
                          name: record.sponsor,
                          v: (chunks) => <bdi>{chunks}</bdi>,
                        })}
                      </p>
                    )}
                  </div>
                )}
                {!phone && (open || report) && (
                  <div className={css.primaryActions}>
                    {open}
                    {report}
                  </div>
                )}
              </div>
            </Tray>
            {!wide && (
              <div className={css.detailsFold}>
                <FoldRow label={t("web.files.linkCard.detailsLabel")}>
                  <Card>{factsBlock}</Card>
                </FoldRow>
              </div>
            )}
          </div>
          {wide && <aside className={css.rail}>{factsBlock}</aside>}
        </div>
      </div>
      {phone &&
        (report || open) &&
        (panel ? (
          <Dock>
            <DialogFooter className={css.linkActions} data-ends-as-dialog="">
              {report}
              {open}
            </DialogFooter>
          </Dock>
        ) : (
          <PhoneWorkspaceFooter>
            <Dock>
              <DialogFooter className={css.linkActions} data-ends-as-dialog="">
                {report}
                {open}
              </DialogFooter>
            </Dock>
          </PhoneWorkspaceFooter>
        ))}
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
