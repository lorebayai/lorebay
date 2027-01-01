"use client";

import { useTranslations } from "#translator";
import { archiveEffect } from "../space-archive-words";
import type { OverlayLifecycle } from "../../../../shell/overlay-presence";
import { followRouteLink } from "../../../../shell/route-navigation";
import { Button } from "@lorebay/ui/button";
import {
  ArchiveCredit,
  HealthFigure,
  PeopleFacts,
  SpaceHolding,
  SpaceSignal,
  SpaceTile,
  type DirectorySpace as Space,
} from "@lorebay/ui/space-card";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import type { RefObject } from "react";
import { DialogDone } from "../../../../shell/dialog-parts";
import { DirectoryDialog } from "./directory-dialog";

export function SpaceRecord({
  lifecycle,
  space,
  phone,
  openHref,
  showLooks,
  showGoals,
  offline,
  canJoin,
  canRestore,
  joining,
  outcome,
  onClose,
  onJoin,
  onConfirmOwner,
  onRestore,
  onNavigate,
  origin,
}: {
  lifecycle: OverlayLifecycle;
  space: Space;
  phone: boolean;
  openHref?: string;
  showLooks: boolean;
  showGoals: boolean;
  offline: boolean;
  canJoin: boolean;
  canRestore: boolean;
  joining?: boolean;
  outcome?: WriteOutcome;
  onClose: () => void;
  onJoin: (space: Space) => void;
  onConfirmOwner: (space: Space) => void;
  onRestore: (space: Space) => void;
  onNavigate?: (href: string) => void;
  origin: RefObject<HTMLElement | null>;
}) {
  const t = useTranslations();
  const privateTeaser = !space.joined && space.visibility === "Private";
  const size = phone ? "touch" : "lg";
  const open = openHref && (
    <Button
      size={size}
      variant="secondary"
      render={<a href={openHref} />}
      onClick={(event) => {
        followRouteLink(event, openHref, onNavigate);
      }}
    >
      {t("web.spaces.spaceRecord.openSpace")}
    </Button>
  );
  const join = canJoin && !space.joined && !space.archived && (
    <Button
      size={size}
      variant="primary"
      disabled={offline}
      loading={joining}
      onClick={() => {
        if (privateTeaser) onConfirmOwner(space);
        else onJoin(space);
      }}
    >
      {privateTeaser
        ? t("web.spaces.spaceRecord.joinAsOwnerTrigger")
        : t("web.spaces.spaceRecord.join")}
    </Button>
  );
  const showRestore = Boolean(space.archived && canRestore && !offline);
  const hasTwoActions = Boolean(showRestore && openHref);
  const actionFooter = showRestore ? (
    <>
      {open}
      <Button
        size={size}
        variant="secondary"
        loading={outcome?.kind === "pending"}
        focusableWhenDisabled
        onClick={() => {
          onRestore(space);
        }}
      >
        {t("web.spaces.spaceRecord.restore")}
      </Button>
    </>
  ) : (
    open || join
  );
  const footer = actionFooter ? (
    hasTwoActions || !phone ? (
      actionFooter
    ) : (
      <>
        {actionFooter}
        <DialogDone variant="ghost" />
      </>
    )
  ) : phone ? (
    <DialogDone variant="primary" />
  ) : undefined;

  return (
    <DirectoryDialog
      lifecycle={lifecycle}
      phone={phone}
      full={Boolean(openHref) && space.joined && !space.archived}
      onClose={onClose}
      origin={origin}
      title={
        <>
          {showLooks && <SpaceTile space={space} />}
          <bdi>{space.name}</bdi>
        </>
      }
      footer={footer}
      equalActions={Boolean(
        space.archived && canRestore && !offline && openHref,
      )}
    >
      {space.joined && space.archived && (
        <>
          <ArchiveCredit space={space} />
          <p>{archiveEffect(t)}</p>
        </>
      )}
      {privateTeaser ? (
        <p>{t("web.spaces.spaceRecord.privateTeaser")}</p>
      ) : (
        <>
          {!space.archived &&
            space.joined &&
            space.visibility === "Private" && (
              <p>{t("web.spaces.spaceRecord.privateLabel")}</p>
            )}
          {space.about && <p>{space.about}</p>}
          {openHref && space.joined && (
            <>
              {showGoals && (space.goalCount ?? space.goals.length) > 0 ? (
                <HealthFigure
                  goals={space.goals}
                  total={space.goalCount}
                  mode="marks"
                />
              ) : (
                <SpaceHolding space={space} />
              )}
              <SpaceSignal space={space} />
            </>
          )}
          <PeopleFacts
            space={space}
            faces={Boolean(openHref) && space.joined}
            disclose
          />
        </>
      )}
      <OutcomeLine outcome={outcome} />
    </DirectoryDialog>
  );
}

export function OwnerJoin({
  lifecycle,
  space,
  phone,
  joining,
  outcome,
  onClose,
  onJoin,
  origin,
  organization,
}: {
  lifecycle: OverlayLifecycle;
  space: Space;
  organization: string;
  phone: boolean;
  joining?: boolean;
  outcome?: WriteOutcome;
  onClose: () => void;
  onJoin: (space: Space) => void;
  origin: RefObject<HTMLElement | null>;
}) {
  const t = useTranslations();
  return (
    <DirectoryDialog
      lifecycle={lifecycle}
      phone={phone}
      onClose={onClose}
      origin={origin}
      title={
        <span>
          {t.rich("web.spaces.spaceRecord.ownerJoinTitle", {
            space: space.name,
            name: (chunks) => <bdi>{chunks}</bdi>,
          })}
        </span>
      }
      footer={
        <>
          <Button
            size={phone ? "touch" : "lg"}
            variant="primary"
            loading={joining}
            onClick={() => {
              onJoin(space);
            }}
          >
            {t("web.spaces.spaceRecord.ownerJoinConfirm")}
          </Button>
          <Button
            size={phone ? "touch" : "lg"}
            variant="secondary"
            onClick={onClose}
          >
            {t("web.spaces.spaceRecord.cancel")}
          </Button>
        </>
      }
    >
      <p>
        {t.rich("web.spaces.spaceRecord.ownerJoinBody", {
          organization,
          org: (chunks) => <bdi>{chunks}</bdi>,
        })}
      </p>
      <OutcomeLine outcome={outcome} />
    </DirectoryDialog>
  );
}
