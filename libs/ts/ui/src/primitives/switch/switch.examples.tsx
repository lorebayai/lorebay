"use client";

import { Settings } from "lucide-react";
import {
  useEffect,
  useRef,
  useState,
  type ReactElement,
  type ReactNode,
} from "react";
import { Card } from "../card";
import { createToaster, ToastRegion, type ToastRegionProps } from "../toast";
import { Tray, TrayHeader } from "../tray";
import { SwitchRow } from "./switch";
import styles from "./switch-stories.module.css";

const initialSettings = { shortcuts: true, digest: false };
type EditableSetting = keyof typeof initialSettings;
const labels = {
  shortcuts: {
    label: "Single-key shortcuts",
    description: "Letters and numbers act as shortcuts.",
  },
  digest: {
    label: "Summary email",
    description: "What waits on you, at 8:00 AM.",
  },
};
const longLabels = {
  shortcuts: {
    label: "Single-key shortcuts in lists, boards and the search palette",
    description:
      "Letters and numbers act as shortcuts, except while you type in a field.",
  },
  digest: {
    label: "Summary email",
    description: "What waits on you, at 8:00 AM Central European Summer Time.",
  },
};

type SettingsSwitchExampleProps = {
  managedBy: string;
  longContent?: boolean;
  phone?: { header: ReactNode; footer: ReactNode };
  renderFrame?: (
    body: ReactNode,
    region: ReactElement<ToastRegionProps>,
  ) => ReactNode;
};

export function SettingsSwitchExample({
  managedBy,
  longContent,
  phone,
  renderFrame,
}: SettingsSwitchExampleProps) {
  const [toaster] = useState(() => createToaster());
  const [settings, setSettings] = useState(initialSettings);
  const currentSettings = useRef(initialSettings);
  const latestChange = useRef<{ id: EditableSetting; previous: boolean }>(null);
  const content = longContent ? longLabels : labels;
  const variant = phone || renderFrame ? "phone" : undefined;

  useEffect(() => {
    return () => {
      toaster.dismiss();
    };
  }, [toaster]);

  function applySetting(id: EditableSetting, checked: boolean) {
    const next = { ...currentSettings.current, [id]: checked };
    currentSettings.current = next;
    setSettings(next);
  }

  function changeSetting(id: EditableSetting, checked: boolean) {
    const previous = currentSettings.current[id];
    if (checked === previous) return;

    const change = { id, previous };
    latestChange.current = change;
    applySetting(id, checked);
    toaster("Saved", {
      id: "settings-saved",
      action: {
        label: "Undo",
        onAction: () => {
          if (latestChange.current === change) {
            latestChange.current = null;
            applySetting(change.id, change.previous);
          }
        },
      },
    });
  }

  const body = (
    <Tray>
      <TrayHeader icon={Settings} heading={<h2>Settings</h2>} />
      <Card className={styles.card} data-variant={variant}>
        {(["shortcuts", "digest"] as const).map((id) => (
          <SwitchRow
            key={id}
            {...content[id]}
            variant={variant}
            switchProps={{
              checked: settings[id],
              onCheckedChange: (checked) => {
                changeSetting(id, checked);
              },
            }}
          />
        ))}
        <SwitchRow
          label="Storage alerts"
          description="Email admins when storage passes 80%."
          variant={variant}
          locked={{ state: "On", reason: `Set by ${managedBy}` }}
        />
      </Card>
    </Tray>
  );
  const region = (
    <ToastRegion
      toaster={toaster}
      variant={variant}
      className={renderFrame ? undefined : styles.toastRegion}
    />
  );

  return renderFrame ? (
    renderFrame(body, region)
  ) : (
    <div className={styles.stage} data-variant={variant}>
      {phone?.header}
      <div className={styles.body}>{body}</div>
      {phone?.footer}
      {region}
    </div>
  );
}
