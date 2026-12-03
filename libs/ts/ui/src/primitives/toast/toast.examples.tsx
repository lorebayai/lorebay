"use client";

import { CircleAlert, Link2 } from "lucide-react";
import {
  useEffect,
  useRef,
  useState,
  type ReactElement,
  type ReactNode,
} from "react";
import { Button } from "../button";
import {
  createToaster,
  Toast,
  ToastAction,
  ToastClose,
  ToastDescription,
  ToastProgress,
  ToastRegion,
  ToastTitle,
  type ToastRegionProps,
} from "./toast";
import styles from "./toast-stories.module.css";

export type ToastSceneProps = {
  phone?: boolean;
  disabled?: boolean;
  renderFrame?: (
    body: ReactNode,
    region: ReactElement<ToastRegionProps>,
  ) => ReactNode;
  renderPins: (
    unpin: (name: string, restore: () => void) => void,
    dismiss: () => void,
  ) => ReactNode;
};

export function ToastScene({
  phone,
  disabled,
  renderPins,
  renderFrame,
}: ToastSceneProps) {
  const [toaster] = useState(() => createToaster());
  const retry = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);

  useEffect(() => {
    return () => {
      clearTimeout(retry.current);
      toaster.dismiss();
    };
  }, [toaster]);

  const body = (
    <>
      {renderPins(
        (name, restore) => {
          toaster(`Unpinned ${name}`, {
            action: { label: "Undo", onAction: restore },
          });
        },
        () => {
          toaster.dismiss();
        },
      )}
      {!phone && (
        <div className={styles.triggers}>
          <span>Other toasts</span>
          <Button
            type="button"
            size="sm"
            leadingIcon={Link2}
            disabled={disabled}
            onClick={() => {
              toaster.success("Link copied");
            }}
          >
            Link copied
          </Button>
          <Button
            type="button"
            size="sm"
            leadingIcon={CircleAlert}
            disabled={disabled}
            onClick={() => {
              toaster.error("Couldn't save the pin.", {
                duration: Infinity,
                description: "Check your connection.",
                action: {
                  label: "Retry",
                  onAction: () => {
                    clearTimeout(retry.current);
                    retry.current = setTimeout(() => {
                      toaster.success("Saved the pin");
                    }, 450);
                  },
                },
              });
            }}
          >
            Error with Retry
          </Button>
        </div>
      )}
    </>
  );
  const region = (
    <ToastRegion
      toaster={toaster}
      variant={phone ? "phone" : undefined}
      className={
        renderFrame ? undefined : phone ? styles.phoneRegion : styles.region
      }
    >
      {() => (
        <Toast>
          <ToastTitle />
          <ToastDescription />
          <ToastAction />
          <ToastClose aria-label="Dismiss" />
          <ToastProgress />
        </Toast>
      )}
    </ToastRegion>
  );

  return renderFrame ? (
    renderFrame(body, region)
  ) : (
    <div className={styles.stage} data-phone={phone ? "" : undefined}>
      {body}
      {region}
    </div>
  );
}
