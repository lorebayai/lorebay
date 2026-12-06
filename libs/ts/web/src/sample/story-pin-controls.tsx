import { world } from "@lorebay/ui/story-data";
import { AppPinUndoRegion, usePinUndoFeedback } from "../shell/pin-undo";
import { catalogPinSeed, fileCatalog } from "./space-file-catalog";
import {
  createToaster,
  Toast,
  ToastClose,
  ToastRegion,
  ToastTitle,
} from "@lorebay/ui/toast";
import {
  PinButton,
  PinTargetMenu,
  type RecordPinControls,
} from "@lorebay/ui/pin-button";
import {
  createContext,
  useContext,
  useEffect,
  useLayoutEffect,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import {
  belongsOnHome,
  pinNoticeKey,
  StoryPins,
  type PinAccess,
  type PinDestination,
  type PinReader,
  type PinRecord,
  type SavedPin,
} from "./story-pins";

import css from "./story-pin-controls.module.css";

const PinSession = createContext<StoryPins | undefined>(undefined);

export function useStoryPins() {
  const parent = useContext(PinSession);
  const [owned] = useState(() => new StoryPins());
  const pins = parent ?? owned;
  useSyncExternalStore(pins.subscribe, pins.snapshot, pins.snapshot);
  return pins;
}

function PinRefusal({ pins }: { pins: StoryPins }) {
  useSyncExternalStore(pins.subscribe, pins.snapshot, pins.snapshot);
  const refusal = pins.refusal;
  const [toaster] = useState(() => createToaster());
  useEffect(() => {
    toaster.dismiss();
    if (refusal) toaster(refusal.text, { type: "error", duration: Infinity });
  }, [refusal, toaster]);
  useEffect(
    () => () => {
      toaster.dismiss();
    },
    [toaster],
  );
  return (
    <ToastRegion
      aria-label="Pin refusals"
      className={css.refusalRegion}
      align="center"
      side="top"
      toaster={toaster}
      maxVisible={1}
    >
      {() => (
        <Toast className={css.refusalToast}>
          <ToastTitle className={css.refusalTitle} />
          <ToastClose aria-label="Dismiss" />
        </Toast>
      )}
    </ToastRegion>
  );
}

function StoryPinFeedback({ pins }: { pins: StoryPins }) {
  const feedback = usePinUndoFeedback();
  useLayoutEffect(() => pins.rememberFeedback(feedback), [pins, feedback]);
  return null;
}

export function StoryPinRegion({
  children,
  pins,
}: {
  children: ReactNode;
  pins?: StoryPins;
}) {
  const parent = useContext(PinSession);
  const [owned] = useState(() => new StoryPins());
  const model = parent ?? pins ?? owned;
  useLayoutEffect(() => {
    if (parent) return;
    model.rememberSpaceSeed(
      "crew",
      () => ({
        pins: catalogPinSeed(fileCatalog("default", world.me.name), "crew"),
      }),
      true,
    );
  }, [model, parent]);
  if (parent) return children;
  return (
    <PinSession.Provider value={model}>
      <AppPinUndoRegion>
        <StoryPinFeedback pins={model} />
        <PinRefusal pins={model} />
        {children}
      </AppPinUndoRegion>
    </PinSession.Provider>
  );
}

export function withStoryPins<Props extends object>(
  Story: (props: Props) => ReactNode,
) {
  function PinStory(props: Props) {
    return (
      <StoryPinRegion>
        <Story {...props} />
      </StoryPinRegion>
    );
  }
  return PinStory;
}

export function storyPinReader(
  id: string | undefined,
  name: string,
  namespace = "rowanfield",
) {
  return {
    id:
      id ??
      [...world.people].find((record) => record.name === name)?.id ??
      name,
    name,
    namespace,
  };
}

export function usePinAccess(
  pins: StoryPins,
  space: string,
  reader: PinReader,
  access: PinAccess,
) {
  useLayoutEffect(() => pins.rememberAccess(space, reader, access));
}

export function pinMutation(
  pins: StoryPins,
  destination: PinDestination,
  record: PinRecord,
  reader: PinReader,
  options?: {
    saved?: () => void;
    target?: string;
    focus?: () => HTMLElement | null | undefined;
  },
) {
  let removed: Extract<
    ReturnType<StoryPins["change"]>,
    { removed?: unknown }
  >["removed"];
  const key = pinNoticeKey(destination, record);
  const pinnedMessage = options?.target
    ? `Pinned to ${options.target}`
    : `Pinned ${record.title}`;
  const unpinnedMessage = options?.target
    ? `Unpinned from ${options.target}`
    : `Unpinned ${record.title}`;
  function mutate(pinned: boolean, intent?: "undo"): false | undefined {
    if (intent && !removed)
      return pins.refuse("This pin changed after you unpinned it.");
    const result = pins.change(
      destination,
      record,
      reader,
      pinned,
      intent ? removed : undefined,
    );
    if ("refusal" in result) return pins.refuse(result.refusal);
    removed = result.removed;
    if (pinned) options?.saved?.();
    if (!options || intent) return;
    if (pinned) {
      pins.pinFeedback?.pinned(key, pinnedMessage);
    } else if (removed) {
      const origin = pins.pinFeedback?.actionOrigin();
      let source = origin ?? document.activeElement;
      if (!origin && !options.focus)
        requestAnimationFrame(() => {
          if (
            !source?.isConnected ||
            source.matches('[role="menuitemcheckbox"]')
          )
            source = document.activeElement;
        });
      pins.pinFeedback?.unpinned({
        key,
        message: unpinnedMessage,
        restoredMessage: pinnedMessage,
        restore: () => {
          if (mutate(true, "undo") === false) return false;
          requestAnimationFrame(() => {
            const target = options.focus ? options.focus() : source;
            if (target instanceof HTMLElement && target.isConnected)
              target.focus({ preventScroll: true });
          });
        },
      });
    }
  }
  return mutate;
}

export function recordPinControls({
  pins,
  record,
  reader,
  access,
  fallback,
  saved,
  phone = false,
}: {
  pins: StoryPins;
  record: PinRecord;
  reader: PinReader;
  access: PinAccess;
  fallback?: readonly SavedPin[];
  saved?: () => void;
  phone?: boolean;
}): RecordPinControls | undefined {
  if (!access.readable) return;
  const space = { kind: "space", space: record.space } as const;
  const home = { kind: "home", reader } as const;
  const existing = pins
    .pins(space, fallback)
    .find(({ id, kind }) => id === record.id && kind === record.kind);
  const direct =
    existing && existing.version === record.version ? existing : undefined;
  const attribution = direct && `Pinned by ${direct.by}`;
  const canShare = access.lead && access.writable;
  const canPersonalize = belongsOnHome(record);
  const spaceAction = pinMutation(pins, space, record, reader, {
    saved,
    target: phone || canPersonalize ? "Overview" : undefined,
  });
  const homeAction = pinMutation(pins, home, record, reader, {
    target: "Home",
  });
  const targets = [
    ...(canShare
      ? [{ id: "space", label: "Overview", pinned: Boolean(direct) }]
      : []),
    ...(canPersonalize
      ? [
          {
            id: "home",
            label: "Home",
            pinned: pins
              .pins(home)
              .some(
                ({ id, kind, space }) =>
                  id === record.id &&
                  kind === record.kind &&
                  space === record.space,
              ),
          },
        ]
      : []),
  ];
  const onTargetChange = (id: string, pinned: boolean, intent?: "undo") =>
    id === "space" ? spaceAction(pinned, intent) : homeAction(pinned, intent);
  const more = targets.length
    ? { objectName: record.title, targets, onTargetChange }
    : undefined;
  if (phone)
    return {
      header: attribution ? (
        <PinButton viewer attribution={attribution} />
      ) : undefined,
      more,
    };
  if (canShare && !canPersonalize)
    return {
      header: (
        <PinButton
          objectName={record.title}
          pinned={Boolean(direct)}
          attribution={attribution}
          onPinnedChange={spaceAction}
        />
      ),
      more,
    };
  return {
    header: (
      <>
        {more && <PinTargetMenu {...more} />}
        {attribution && <PinButton viewer attribution={attribution} />}
      </>
    ),
    more,
  };
}

export function useStoryRecordPin(
  record: PinRecord,
  reader: PinReader,
  access: PinAccess,
  phone: boolean,
) {
  const pins = useStoryPins();
  usePinAccess(pins, record.space, reader, access);
  return recordPinControls({ pins, record, reader, access, phone });
}
