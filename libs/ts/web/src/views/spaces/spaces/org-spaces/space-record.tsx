"use client";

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
  const privateTeaser = !openHref && space.visibility === "Private";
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
      Open space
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
      {privateTeaser ? "Join as Space owner…" : "Join"}
    </Button>
  );
  const footer =
    space.archived && canRestore && !offline ? (
      <Button
        size={size}
        variant="secondary"
        onClick={() => {
          onRestore(space);
        }}
      >
        Restore
      </Button>
    ) : (
      open || join
    );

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
    >
      {openHref && space.archived && (
        <>
          <ArchiveCredit space={space} />
          <p>This space is read-only.</p>
        </>
      )}
      {privateTeaser ? (
        <p>
          Private · Only its members and anyone with reach into every space can
          find it
        </p>
      ) : (
        <>
          {!space.archived &&
            space.joined &&
            space.visibility === "Private" && <p>Private</p>}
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
  return (
    <DirectoryDialog
      lifecycle={lifecycle}
      phone={phone}
      onClose={onClose}
      origin={origin}
      title={
        <span>
          Join <bdi>{space.name}</bdi> as Space owner?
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
            Join as Space owner
          </Button>
          <Button
            size={phone ? "touch" : "lg"}
            variant="secondary"
            onClick={onClose}
          >
            Cancel
          </Button>
        </>
      }
    >
      <p>
        You’ll be able to read and decide in this space. Its Owners and Admins
        will be told, and {organization}’s audit log will record your join.
      </p>
      <OutcomeLine outcome={outcome} />
    </DirectoryDialog>
  );
}
