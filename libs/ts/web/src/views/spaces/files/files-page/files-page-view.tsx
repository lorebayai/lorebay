"use client";

import { useTranslations } from "#translator";
import { isReleased } from "../../../../capabilities";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  allowedRouteHref,
  routeIsVisible,
  sceneRouteHref,
  sceneScopeKey,
  viewStateKey,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import { TaskNavigation } from "../../tasks/task-page/frame";
import { fileRoutes, filesAddress } from "../file-view/file-record";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import { resultReadKey } from "../../requests/read-first-keys";
import {
  TaskResultReview,
  TaskReviewActions,
  type TaskResultReviewRecord,
} from "../../tasks/task-page/task-result-review";
import { SpaceNotice, type SpaceNoticeData } from "../../spaces/space-notice";
import { Button } from "@lorebay/ui/button";
import {
  ConfirmDialog,
  type ConfirmDialogProps,
} from "@lorebay/ui/confirm-dialog";
import { Pinned, type PinnedRecord } from "@lorebay/ui/pinned";
import {
  EvidenceForChecks,
  evidenceOrderOptions,
} from "@lorebay/ui/evidence-for-checks";
import { IconButton } from "@lorebay/ui/icon-button";
import {
  LatestResults,
  latestResultOrderOptions,
  type LatestResultsOrder,
  type LatestResultsProps,
} from "@lorebay/ui/latest-results";
import {
  Menu,
  MenuContent,
  MenuGroup,
  MenuGroupLabel,
  MenuItem,
  MenuRadioGroup,
  MenuRadioItem,
  MenuSeparator,
  MenuTrigger,
} from "@lorebay/ui/menu";
import {
  FileReviewQueue,
  type FileReviewQueueProps,
} from "@lorebay/ui/file-shelf";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { PageHeader } from "@lorebay/ui/page-header";
import {
  FrameOfflineNotice,
  WithoutFrameOfflineNotice,
} from "../../../../shell/frame-offline-notice";
import { SearchField } from "@lorebay/ui/search-field";
import { SidePanel } from "@lorebay/ui/side-panel";
import { Storage } from "@lorebay/ui/storage";
import { WidgetFrame } from "@lorebay/ui/widget-frame";
import { WidgetPage } from "@lorebay/ui/widget-grid";
import { ChevronRight, Ellipsis, type LucideIcon } from "lucide-react";
import { useContext, useRef, useState, type ReactNode } from "react";
import {
  useSpaceLayout,
  type SpaceLayout,
} from "../../spaces/space-layout-editor";
import { useMedia } from "@lorebay/ui/goal-live-road";
import {
  fileGalleryGroups,
  furtherFileWidgets,
  FileWidgetBody,
  type FileWidgetData,
} from "./files-widgets";
import {
  AcceptedLately,
  ByGoal,
  Drafts,
  furtherWidgetOrderConfig,
  Kinds,
  LargestFiles,
  RecentFiles,
  SinceYouLookedWidget,
  type AcceptedLatelyOrder,
  type ByGoalOrder,
  type DraftsOrder,
  type KindOrder,
  type LargestFilesOrder,
  type RecentFilesOrder,
  type SinceYouLookedOrder,
} from "./further-widgets";
import {
  AllFilesView,
  type AllFilesViewProps,
} from "../all-files/all-files-view";
import { FileView, type FileViewProps } from "../file-view/file-view";
import {
  FileOperations,
  FileViewActivity,
  useFileOperations,
  type FileActionResult,
} from "../file-view/file-view-activity";
import { FilesPageLoading, filesTitle } from "./files-loading";
import css from "./files-page-view.module.css";

export type FilesWidget = {
  name: string;
  icon: LucideIcon;

  loading?: boolean;
  onOpen?: () => void;
  onRetry?: () => void;
  onAddToHome?: () => void;
};
export type FileReview = Omit<TaskResultReviewRecord, "onVerdict"> & {
  onVerdict?: (
    verdict: Parameters<NonNullable<TaskResultReviewRecord["onVerdict"]>>[0],
    reason: string | undefined,
    target: {
      namespace: string;
      spaceId: string;
      taskKey: string;
      version: number;
    },
  ) => FileActionResult | Promise<FileActionResult>;
};
export type FilesPageLayout = Omit<SpaceLayout, "editor"> & {
  editor?: Omit<NonNullable<SpaceLayout["editor"]>, "catalog"> & {
    gallery?: {
      open: boolean;
      onOpenChange: (open: boolean) => void;
      onAdded: (kind: string) => void;
    };
  };
};
const fixedFileWidgets = new Set([
  "latest",
  "review",
  "access",
  "pinned",
  "storage",
  "evidence",
]);
export type FilesPageViewProps = SceneNavigation & {
  phone: boolean;
  state: "ready" | "loading" | "offline" | "unknown" | "no-access";
  onRetry: () => void;
  notice?: SpaceNoticeData;
  spaceBanner?: ReactNode;
  storageFooter?: ReactNode;
  limitLineEnd?: ReactNode;
  count: string;
  search: string;
  onSearch: (search: string) => void;
  layout: FilesPageLayout;
  widgetData: FileWidgetData;
  widgets: Readonly<Record<string, FilesWidget | undefined>>;
  reviewQueue?: Pick<FileReviewQueueProps, "summary" | "cards" | "rows"> & {
    taskByFile: Readonly<Record<string, string>>;
    waitMinutesByFile?: Readonly<Record<string, number>>;
  };
  latest?: Pick<
    LatestResultsProps,
    "results" | "historicalArrivals" | "today" | "readerId" | "onOpenResult"
  >;
  onLibrary: () => void;
  library?: AllFilesViewProps & { display: "panel" | "page" | "search" };
  file?: FileViewProps;
  review?: FileReview;
  /** Stop passing it once the trim lands. A refusal keeps the dialog open. */
  trim?: Omit<
    Extract<ConfirmDialogProps, { variant: "required-reason" }>,
    "onConfirm"
  > & {
    planId: string;
    onConfirm: (target: {
      namespace: string;
      spaceId: string;
      planId: string;
    }) => FileActionResult | Promise<FileActionResult>;
  };
  onClose: () => void;
  onBack: () => void;
  receipt?: string;
};

function isInFlight(outcome: FileActionResult) {
  return outcome?.kind === "pending" && !outcome.message;
}

export function FilesPageView(props: FilesPageViewProps) {
  const t = useTranslations();
  const frameBase = useContext(FrameWebBase);
  const operations = useFileOperations();
  const library =
    props.library?.namespace === props.namespace &&
    props.library.spaceId === props.spaceId
      ? props.library
      : undefined;
  const file =
    props.file?.namespace === props.namespace &&
    props.file.spaceId === props.spaceId
      ? props.file
      : undefined;
  const scope = {
    namespace: props.namespace,
    spaceId: props.spaceId,
    spaceSlug: props.spaceSlug,
    navigation: props.navigation,
    webBase: props.webBase ?? frameBase,
  };
  const unknown = (
    <AddressStateView
      state="unknown"
      phone={props.phone}
      backLabel={t("web.files.filesPage.backToSpaces")}
      onBack={props.onBack}
    />
  );
  if (
    !scope.namespace ||
    scope.navigation.namespace !== scope.namespace ||
    !routeIsVisible(scope.navigation, "files")
  )
    return unknown;
  if (props.state === "loading") return <FilesPageLoading />;
  if (props.state === "offline")
    return (
      <AddressStateView
        state="offline"
        phone={props.phone}
        onRetry={props.onRetry}
      />
    );
  if (props.state !== "ready" || !filesAddress(scope, "files")) return unknown;
  return (
    <FileOperations.Provider value={operations}>
      <FilesPage
        key={sceneScopeKey(scope)}
        {...props}
        {...scope}
        file={file}
        library={
          library && {
            ...library,
            phone: props.phone,
          }
        }
      />
    </FileOperations.Provider>
  );
}

function FilesPage(
  props: FilesPageViewProps & {
    webBase: string;
  },
) {
  const t = useTranslations();
  const { namespace, spaceId, spaceSlug, navigation, webBase } = props;
  const parentActive = useContext(FileViewActivity);
  const operations = useContext(FileOperations);
  const scope = { namespace, spaceId, spaceSlug, navigation, webBase };
  const released = navigation.released;
  const canWrite =
    navigation.permissions?.has("write_content") === true && !props.notice;
  const isLead =
    navigation.spaces?.some((space) => space.id === spaceId && space.lead) ??
    false;
  const pinsReleased = isReleased("pins", released);
  const searchReleased = isReleased("file_search", released);
  const canTrim = isLead && canWrite && isReleased("trim", released);
  const libraryAvailable = isReleased("space_pages", released);
  const widgetData = {
    ...props.widgetData,
    prompt: canWrite ? props.widgetData.prompt : undefined,
    isLead,
  };
  const filesEditor = props.layout.editor
    ? (() => {
        const { gallery, ...editor } = props.layout.editor;
        return {
          ...editor,
          catalog: {
            context: "files" as const,
            limit: 12,
            limitReason: t("web.files.filesPage.widgetLimit", { limit: 12 }),
            groups: fileGalleryGroups(released, t),
            templates: [],
            widgetOrder: furtherFileWidgets.map(({ id }) => id),
            galleryOpen: gallery?.open ?? false,
            onGallery: (open: boolean) => {
              gallery?.onOpenChange(open);
            },
            templatesOpen: false,
            onTemplates: () => {},
            onAdded: (kind: string) => {
              gallery?.onAdded(kind);
            },
          },
        };
      })()
    : undefined;
  const layout = useSpaceLayout(
    isLead && canWrite
      ? { ...props.layout, editor: filesEditor }
      : { items: props.layout.items },
    (kind) => (
      <FileWidgetBody kind={kind} content={widgetData} spaceId={spaceId} />
    ),
    isReleased("layout_versions", released),
  );
  const wide = useMedia("(min-width: 1440px)");
  const library =
    props.library &&
    ((libraryAvailable &&
      (props.library.display !== "search" || searchReleased)) ||
      (searchReleased && props.library.display === "search"))
      ? props.library
      : undefined;
  const file = libraryAvailable ? props.file : undefined;
  const reviewHref =
    libraryAvailable &&
    props.review &&
    sceneRouteHref(webBase, scope, "task", props.review.key);
  const review = reviewHref ? props.review : undefined;
  const verdictKey =
    review &&
    viewStateKey("result", namespace, spaceId, review.key, review.version);
  const verdictAction = verdictKey
    ? operations?.operation(verdictKey)
    : undefined;
  const trim = canTrim ? props.trim : undefined;
  const trimAction = trim?.planId
    ? operations?.operation(
        viewStateKey("trim", namespace, spaceId, trim.planId),
      )
    : undefined;
  const [trimTried, setTrimTried] = useState(false);
  const reviewRoutes = ["task", "task_link", ...fileRoutes] as const;
  const reviewDestination = (href?: string) =>
    allowedRouteHref(webBase, navigation, href, reviewRoutes, { spaceId });
  const spaceResults =
    props.latest?.results.filter((result) => result.space.id === spaceId) ?? [];
  const latestResults = spaceResults.flatMap((result) => {
    const href = reviewDestination(result.href);
    return href ? [{ ...result, href }] : [];
  });
  const deniedReviewCards = new Set<string>();
  const reviewCards = props.reviewQueue?.cards.map((card) => {
    if (card.href === undefined) return card;
    const href = reviewDestination(card.href);
    if (!href) {
      deniedReviewCards.add(card.id);
      return { ...card, href: undefined, onOpen: undefined };
    }
    return { ...card, href };
  });
  const projectRow = <
    T extends { secondaryLink?: { label: string; href: string } },
  >(
    row: T,
  ) => {
    const href = allowedRouteHref(
      webBase,
      navigation,
      row.secondaryLink?.href,
      undefined,
      { spaceId },
    );
    return {
      ...row,
      secondaryLink:
        row.secondaryLink && href ? { ...row.secondaryLink, href } : undefined,
    };
  };
  const pins = widgetData.pins.flatMap<PinnedRecord>((pin) => {
    if (pin.space?.id !== spaceId) return [];
    if (pin.access !== "open") return [pin];
    const href = allowedRouteHref(webBase, navigation, pin.href, fileRoutes, {
      spaceId,
    });
    if (!href) return [];
    if (pin.kind !== "file" || !pin.version?.newer) return [{ ...pin, href }];
    const newer = pin.version.newer;
    if (!("href" in newer)) return [{ ...pin, href }];
    const newerHref = allowedRouteHref(
      webBase,
      navigation,
      newer.href,
      fileRoutes,
      { spaceId },
    );
    return [
      {
        ...pin,
        href,
        version: {
          ...pin.version,
          newer: newerHref
            ? { label: newer.label, href: newerHref }
            : undefined,
        },
      },
    ];
  });
  const recordKey = file?.address.record ?? verdictKey ?? library?.display;
  const [swap, setSwap] = useState({ recordKey, contentKey: 0, revision: 0 });
  const [step, setStep] = useState<{ target: string; key: number }>();
  const fileOpen = file !== undefined;
  const keyboardStep =
    fileOpen && step?.target === recordKey ? step : undefined;
  if (swap.recordKey !== recordKey || keyboardStep) {
    const revision = swap.revision + 1;
    setSwap({
      recordKey,
      contentKey: keyboardStep?.key ?? revision,
      revision,
    });
    setStep(undefined);
  }
  const editTrigger = useRef<HTMLButtonElement>(null);
  const [latestOrder, setLatestOrder] =
    useState<LatestResultsOrder>("newest-delivered");
  const [widgetOrders, setWidgetOrders] = useState<
    Readonly<Record<string, string>>
  >({});
  const activeLatestOrder = props.phone ? latestOrder : undefined;
  const editing = Boolean(layout.edit && !props.phone);
  const nonDeniedReviewCards = (reviewCards ?? []).filter(
    (card) => !deniedReviewCards.has(card.id),
  );
  const reviewCount = nonDeniedReviewCards.length;
  const waitMinutesByFile = props.reviewQueue?.waitMinutesByFile;
  const orderedReviewCards = waitMinutesByFile
    ? nonDeniedReviewCards.toSorted(
        (a, b) =>
          (waitMinutesByFile[b.id] ?? 0) - (waitMinutesByFile[a.id] ?? 0),
      )
    : nonDeniedReviewCards;
  const reviewIdentity = (fileId: string) => {
    const taskKey = props.reviewQueue?.taskByFile[fileId];
    return taskKey ? `${spaceId}:${taskKey}` : undefined;
  };
  const resultIdentity = (result: (typeof latestResults)[number]) =>
    `${result.space.id}:${result.taskKey}`;
  const readerId = props.latest?.readerId;
  const sortedLatest = activeLatestOrder
    ? latestResults.toSorted((a, b) => {
        const newest = a.ageMinutes - b.ageMinutes;
        if (activeLatestOrder === "for-me-first") {
          return (
            Number(b.waitsOnId === readerId) -
              Number(a.waitsOnId === readerId) || newest
          );
        }
        return newest;
      })
    : latestResults;
  const shown = new Set<string>();
  const ids = new Set<string>();
  let latest: typeof latestResults = [];
  let latestLimit = 0;
  for (const { kind } of (editing ? layout.edit?.items : undefined) ??
    layout.items) {
    const options =
      kind === "latest"
        ? sortedLatest.map((result) => ({
            id: result.id,
            task: resultIdentity(result),
          }))
        : kind === "review"
          ? orderedReviewCards.map((file) => ({
              id: file.id,
              task: reviewIdentity(file.id),
            }))
          : undefined;
    const count =
      kind === "latest" ? (editing ? 3 : props.phone || wide ? 5 : 4) : 5;
    const taken = new Set<string>();
    const eligible = (options ?? []).filter((item) => {
      if (!item.task || shown.has(item.task) || taken.has(item.task))
        return false;
      if (kind === "latest") taken.add(item.task);
      return true;
    });
    const picked = eligible.slice(0, count);
    for (const entry of picked) {
      if (entry.task) shown.add(entry.task);
      ids.add(kind + ":" + entry.id);
    }
    if (kind === "latest") {
      latest = sortedLatest.filter((result) =>
        eligible.some(({ id }) => id === result.id),
      );
      latestLimit = count;
    }
  }
  const phoneItems =
    props.phone && library?.display !== "search" ? props.layout.items : [];
  const phoneVisibleItems = phoneItems.filter((entry) => {
    const further = furtherFileWidgets.find(({ id }) => id === entry.kind);
    if (further?.gate && !isReleased(further.gate, released)) return false;
    if (entry.kind === "pinned")
      return (
        pinsReleased &&
        Boolean(pins.length || props.widgets[entry.kind]?.loading)
      );
    if (entry.kind === "latest") return Boolean(props.latest);
    if (entry.kind === "review")
      return Boolean(props.reviewQueue && reviewCards);
    return Boolean(props.widgets[entry.kind]);
  });
  type PhoneOrderGroup = {
    id: string;
    label: string;
    value: string;
    options: readonly { readonly value: string; readonly label: string }[];
    onChange: (value: string) => void;
  };
  const phoneOrderGroups: readonly PhoneOrderGroup[] =
    phoneVisibleItems.flatMap((entry): PhoneOrderGroup[] => {
      const widget = props.widgets[entry.kind];
      if (entry.kind === "latest") {
        const options = latestResultOrderOptions(t);
        return [
          {
            id: entry.id,
            label: t("web.files.filesPage.orderWidget", {
              name: widget?.name ?? entry.kind,
            }),
            value: latestOrder,
            options,
            onChange: (value: string) => {
              const next = options.find((item) => item.value === value)?.value;
              if (next) setLatestOrder(next);
            },
          },
        ];
      }
      const config =
        entry.kind === "evidence"
          ? {
              defaultValue: "lacking-evidence-first",
              options: evidenceOrderOptions(t),
            }
          : furtherWidgetOrderConfig(entry.kind, t);
      if (!config) return [];
      const current = widgetOrders[entry.id] ?? config.defaultValue;
      const options: readonly {
        readonly value: string;
        readonly label: string;
      }[] = config.options;
      return [
        {
          id: entry.id,
          label: t("web.files.filesPage.orderWidget", {
            name: widget?.name ?? entry.kind,
          }),
          value: current,
          options,
          onChange: (value: string) => {
            const next = options.find((item) => item.value === value)?.value;
            if (next)
              setWidgetOrders((prev) => ({ ...prev, [entry.id]: next }));
          },
        },
      ];
    });
  const phoneAddToHome = isReleased("home", released)
    ? phoneVisibleItems.flatMap((entry) => {
        const widget = props.widgets[entry.kind];
        if (!widget?.onAddToHome) return [];
        return [
          {
            id: entry.id,
            label: t("web.files.filesPage.addWidgetToHome", {
              name: widget.name,
            }),
            onSelect: widget.onAddToHome,
          },
        ];
      })
    : [];
  const phoneCanEdit = Boolean(
    props.phone &&
    layout.onEdit &&
    !layout.edit &&
    library?.display !== "search",
  );
  const phoneHasMenu =
    props.phone &&
    (phoneCanEdit || phoneOrderGroups.length > 0 || phoneAddToHome.length > 0);
  const verdictActions =
    !file &&
    review?.onVerdict &&
    canWrite &&
    verdictAction &&
    !verdictAction.pending ? (
      <TaskReviewActions
        key={verdictKey}
        textKey={resultReadKey(
          spaceId,
          review.id ?? review.key,
          review.version,
        )}
        phone={props.phone}
        asker={review.asker}
        version={review.version}
        named
        canAccept={review.canAccept}
        canRequestChanges={review.canRequestChanges}
        currentTaskKey={review.key}
        canDecline={false}
        onDecide={(verdict, reason) => {
          verdictAction.submit(() =>
            review.onVerdict?.(verdict, reason, {
              namespace,
              spaceId,
              taskKey: review.key,
              version: review.version,
            }),
          );
        }}
        stacked
        actionSize="page-action"
      />
    ) : undefined;
  const verdictOutcome = file ? undefined : verdictAction?.outcome;
  const opened = Boolean(file || review) || library?.display === "panel";
  const selectedFile =
    file && (file.state === undefined || file.state === "ready")
      ? file.files.find(
          ({ id, href }) =>
            id === file.address.record &&
            allowedRouteHref(webBase, navigation, href, fileRoutes, {
              spaceId,
            }),
        )
      : undefined;
  const pane = {
    open: opened,
    onOpenChange: (open: boolean) => {
      if (!open) props.onClose();
    },
    label:
      file && props.phone
        ? (selectedFile?.title ?? t("web.files.filesPage.file"))
        : file
          ? t("web.files.filesPage.file")
          : (review?.title ?? t("web.files.filesPage.allFiles")),
    closeLabel: t("web.files.filesPage.close"),
    contentKey: swap.contentKey,
    footer:
      verdictActions || (verdictOutcome && !isInFlight(verdictOutcome)) ? (
        <TaskNavigation.Provider value={scope}>
          <OutcomeLine className={css.outcome} outcome={verdictOutcome} />
          {verdictActions}
        </TaskNavigation.Provider>
      ) : undefined,
  };
  const record = file ? (
    <FileView
      {...file}
      {...scope}
      key={file.address.record}
      paneHeader={props.phone && !!selectedFile}
      state={
        props.notice && (!file.state || file.state === "ready")
          ? "offline"
          : file.state
      }
      onRetry={props.notice?.onRetry ?? file.onRetry}
      onAddress={(address, source) => {
        setStep(
          source === "keyboard"
            ? { target: address.record, key: swap.contentKey }
            : undefined,
        );
        file.onAddress(address);
      }}
    />
  ) : review ? (
    <TaskNavigation.Provider value={scope}>
      <TaskResultReview
        presentation="files-record"
        textKey={resultReadKey(
          spaceId,
          review.id ?? review.key,
          review.version,
        )}
        review={{
          ...review,
          onVerdict: undefined,
          files: review.files.map(projectRow),
        }}
        phone={props.phone}
      />
    </TaskNavigation.Provider>
  ) : library?.display === "panel" ? (
    <AllFilesView {...library} {...scope} heading={!props.phone} />
  ) : null;
  const phonePanel = props.phone && (
    <FileViewActivity value={parentActive && fileOpen}>
      <SidePanel {...pane} variant="record">
        {record}
      </SidePanel>
    </FileViewActivity>
  );
  const summary = (
    <>
      <SpaceNotice notice={props.notice} />
      {searchReleased && (
        <div className={css.search}>
          <SearchField
            data-section-search=""
            label={t("web.files.filesPage.search")}
            placeholder={t("web.files.filesPage.search")}
            value={props.search}
            onValueChange={props.onSearch}
          />
        </div>
      )}
      {props.receipt && <p role="status">{props.receipt}</p>}
    </>
  );
  const board =
    library?.display === "page" ? (
      <AllFilesView {...library} {...scope} spaceBanner={props.spaceBanner} />
    ) : (
      <WidgetPage
        {...layout}
        editTrigger={props.phone ? editTrigger : undefined}
        variant="reorder-only"
        phone={props.phone}
        controls={(item) =>
          fixedFileWidgets.has(item.kind)
            ? undefined
            : { sizes: [], removable: true }
        }
        before={
          <>
            {summary}
            {library?.display === "search" && (
              <WithoutFrameOfflineNotice>
                <AllFilesView {...library} {...scope} />
              </WithoutFrameOfflineNotice>
            )}
          </>
        }
        items={library?.display === "search" ? [] : props.layout.items}
        name={(kind) => props.widgets[kind]?.name ?? kind}
        header={(edit) => (
          <>
            <PageHeader
              className={css.pageHeader}
              title={filesTitle(t)}
              description={props.count}
              actions={
                <>
                  {libraryAvailable && (
                    <Button
                      variant="ghost"
                      size="page-action"
                      trailingIcon={ChevronRight}
                      onClick={props.onLibrary}
                    >
                      {t("web.files.filesPage.allFiles")}
                    </Button>
                  )}
                  {props.phone
                    ? phoneHasMenu && (
                        <Menu presentation="sheet">
                          <MenuTrigger
                            render={
                              <IconButton
                                ref={editTrigger}
                                icon={Ellipsis}
                                label={t("web.files.filesPage.moreActions")}
                              />
                            }
                          />
                          <MenuContent align="end">
                            {phoneCanEdit && (
                              <MenuItem onSelect={layout.onEdit}>
                                {t("web.files.filesPage.editLayout")}
                              </MenuItem>
                            )}
                            {phoneOrderGroups.map((group, index) => (
                              <MenuGroup key={group.id}>
                                {(phoneCanEdit || index > 0) && (
                                  <MenuSeparator />
                                )}
                                <MenuGroupLabel>{group.label}</MenuGroupLabel>
                                <MenuRadioGroup
                                  value={group.value}
                                  onValueChange={group.onChange}
                                >
                                  {group.options.map((option) => (
                                    <MenuRadioItem
                                      key={option.value}
                                      value={option.value}
                                    >
                                      {option.label}
                                    </MenuRadioItem>
                                  ))}
                                </MenuRadioGroup>
                              </MenuGroup>
                            ))}
                            {phoneAddToHome.length > 0 && (
                              <>
                                {(phoneCanEdit ||
                                  phoneOrderGroups.length > 0) && (
                                  <MenuSeparator />
                                )}
                                {phoneAddToHome.map((item) => (
                                  <MenuItem
                                    key={item.id}
                                    onSelect={item.onSelect}
                                  >
                                    {item.label}
                                  </MenuItem>
                                ))}
                              </>
                            )}
                          </MenuContent>
                        </Menu>
                      )
                    : edit}
                </>
              }
            />
            {props.spaceBanner}
            {!props.notice && <FrameOfflineNotice />}
          </>
        )}
        renderWidget={(entry, editing) => {
          const widget = props.widgets[entry.kind];
          const further = furtherFileWidgets.find(
            ({ id }) => id === entry.kind,
          );
          if (further?.gate && !isReleased(further.gate, released)) return null;
          if (entry.kind === "pinned" && !pinsReleased) return null;
          if (entry.kind === "latest" && props.latest) {
            return (
              <LatestResults
                {...props.latest}
                variant="cover-shelf"
                headingLevel={2}
                results={latest}
                delivered={spaceResults}
                limit={latestLimit}
                spaceId={spaceId}
                arrivals={
                  isReleased("figures", released) &&
                  Boolean(props.latest.historicalArrivals?.length)
                }
                size={props.phone ? "phone" : entry.size}
                state={
                  widget?.onRetry
                    ? { kind: "failed", onRetry: widget.onRetry }
                    : undefined
                }
                seeAll={
                  editing || !widget?.onOpen
                    ? undefined
                    : { onClick: widget.onOpen }
                }
                order={props.phone ? latestOrder : undefined}
                orders={props.phone ? [latestOrder] : undefined}
                menu={
                  !props.phone &&
                  widget?.onAddToHome &&
                  isReleased("home", released)
                    ? { onAddToHome: widget.onAddToHome }
                    : undefined
                }
              />
            );
          }
          if (entry.kind === "review" && props.reviewQueue && reviewCards) {
            return (
              <FileReviewQueue
                {...props.reviewQueue}
                count={reviewCount}
                cards={orderedReviewCards.filter((row) =>
                  ids.has("review:" + row.id),
                )}
                rows={props.reviewQueue.rows
                  .filter(
                    (row) =>
                      ids.has("review:" + row.id) &&
                      !deniedReviewCards.has(row.id),
                  )
                  .toSorted((a, b) =>
                    waitMinutesByFile
                      ? (waitMinutesByFile[b.id] ?? 0) -
                        (waitMinutesByFile[a.id] ?? 0)
                      : 0,
                  )
                  .map(projectRow)}
                size={props.phone ? "phone" : entry.size}
                onOpen={editing ? undefined : widget?.onOpen}
                menu={
                  !props.phone &&
                  widget?.onAddToHome &&
                  isReleased("home", released)
                    ? { onAddToHome: widget.onAddToHome }
                    : undefined
                }
              />
            );
          }
          if (!widget) return null;
          const frame = {
            headingLevel: 2 as const,
            size: props.phone ? ("phone" as const) : entry.size,
            state: widget.onRetry
              ? { kind: "failed" as const, onRetry: widget.onRetry }
              : widget.loading
                ? { kind: "loading" as const }
                : undefined,
            headerActions: entry.kind !== "storage" &&
              !editing &&
              widget.onOpen && (
                <Button
                  variant="ghost"
                  size="sm"
                  aria-label={t("web.files.filesPage.seeAllLabel", {
                    name: widget.name,
                  })}
                  onClick={widget.onOpen}
                >
                  {t("web.files.filesPage.seeAll")}
                </Button>
              ),
            menu:
              !props.phone && widget.onAddToHome && isReleased("home", released)
                ? { onAddToHome: widget.onAddToHome }
                : undefined,
          };
          const widgetOrder = widgetOrders[entry.id];
          if (entry.kind === "storage") {
            const { storage } = widgetData;
            if (!storage && frame.state)
              return (
                <Storage {...frame} state={frame.state} orgName={namespace} />
              );
            return (
              storage && (
                <Storage
                  {...storage}
                  {...frame}
                  spaceId={spaceId}
                  projection={
                    isReleased("figures", released)
                      ? storage.projection
                      : undefined
                  }
                  onTrimOlderVersions={
                    canTrim ? storage.onTrimOlderVersions : undefined
                  }
                  limitLineEnd={props.limitLineEnd}
                  footer={props.storageFooter}
                />
              )
            );
          }
          if (entry.kind === "evidence") {
            return (
              <EvidenceForChecks
                {...widgetData.evidence}
                {...frame}
                order={
                  props.phone
                    ? (evidenceOrderOptions(t).find(
                        (option) => option.value === widgetOrder,
                      )?.value ?? "lacking-evidence-first")
                    : undefined
                }
                hideMenu={props.phone}
                spaceId={spaceId}
              />
            );
          }
          if (entry.kind === "pinned" && (pins.length || widget.loading))
            return (
              <Pinned
                {...frame}
                context={{ page: "space", spaceId, view: "files" }}
                pins={pins}
              />
            );
          if (entry.kind === "accepted-lately") {
            return (
              <AcceptedLately
                {...frame}
                order={
                  props.phone ? (widgetOrder as AcceptedLatelyOrder) : undefined
                }
                hideMenu={props.phone}
                items={widgetData.accepted ?? []}
              />
            );
          }
          if (entry.kind === "by-goal") {
            return (
              <ByGoal
                {...frame}
                order={props.phone ? (widgetOrder as ByGoalOrder) : undefined}
                hideMenu={props.phone}
                goals={widgetData.byGoal ?? []}
              />
            );
          }
          if (entry.kind === "since-you-looked") {
            return (
              <SinceYouLookedWidget
                {...frame}
                order={
                  props.phone ? (widgetOrder as SinceYouLookedOrder) : undefined
                }
                hideMenu={props.phone}
                changes={widgetData.since ?? { goals: [], newest: [] }}
              />
            );
          }
          if (entry.kind === "drafts") {
            return (
              <Drafts
                {...frame}
                order={props.phone ? (widgetOrder as DraftsOrder) : undefined}
                hideMenu={props.phone}
                drafts={widgetData.drafts ?? []}
              />
            );
          }
          if (entry.kind === "recent-files") {
            return (
              <RecentFiles
                {...frame}
                order={
                  props.phone ? (widgetOrder as RecentFilesOrder) : undefined
                }
                hideMenu={props.phone}
                files={widgetData.recent ?? []}
              />
            );
          }
          if (entry.kind === "kinds") {
            return (
              <Kinds
                {...frame}
                order={props.phone ? (widgetOrder as KindOrder) : undefined}
                hideMenu={props.phone}
                kinds={widgetData.kinds ?? []}
              />
            );
          }
          if (entry.kind === "largest") {
            return (
              <LargestFiles
                {...frame}
                order={
                  props.phone ? (widgetOrder as LargestFilesOrder) : undefined
                }
                hideMenu={props.phone}
                files={widgetData.largest ?? []}
              />
            );
          }
          return (
            <WidgetFrame title={widget.name} {...frame}>
              <FileWidgetBody
                kind={entry.kind}
                content={widgetData}
                spaceId={spaceId}
              />
            </WidgetFrame>
          );
        }}
      />
    );
  return (
    <>
      {props.phone || library?.display === "page" ? (
        board
      ) : (
        <FileViewActivity value={parentActive && fileOpen}>
          <SidePanel {...pane} variant="record" list={board}>
            <WithoutFrameOfflineNotice>{record}</WithoutFrameOfflineNotice>
          </SidePanel>
        </FileViewActivity>
      )}
      {phonePanel}
      {trim && trimAction && (
        <ConfirmDialog
          open
          {...trim}
          confirmDisabled={trim.confirmDisabled || trimAction.pending}
          confirmLoading={trim.confirmLoading || isInFlight(trimAction.outcome)}
          onOpenChange={(open, details) => {
            // The host closes the dialog once the trim lands, so a refusal stays readable.
            if (!open && details.reason === "action") {
              details.cancel();
              return;
            }
            // Nobody has read the answer to a trim that still runs.
            setTrimTried(trimAction.pending);
            trim.onOpenChange?.(open, details);
          }}
          onConfirm={() => {
            setTrimTried(true);
            trimAction.submit(() =>
              trim.onConfirm({ namespace, spaceId, planId: trim.planId }),
            );
          }}
        >
          {trim.children}
          <OutcomeLine
            outcome={
              trimTried || trimAction.pending ? trimAction.outcome : undefined
            }
          />
        </ConfirmDialog>
      )}
    </>
  );
}
