"use client";

import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import qrcode from "qrcode-generator";
import {
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";
import { useFormats } from "../../format";
import { partClassName } from "../../styles/part-class-name";
import { Button } from "../button";
import { Card } from "../card";
import { CopyButton } from "../copy-button";
import { Disclosure, DisclosurePanel, DisclosureTrigger } from "../disclosure";
import styles from "./qr-code.module.css";

export type QrCodeProps = Omit<PartProps<"svg">, "children" | "value"> & {
  /** Text to encode locally as up to 2,953 bytes of UTF-8. */
  value: string;
  variant?: "authenticator";
};

const quietZone = 4;
const maxPayloadBytes = 2953;

export function fitsQrCode(value: string): boolean {
  return new TextEncoder().encode(value).length <= maxPayloadBytes;
}

function makeSymbol(value: string) {
  const bytes = new TextEncoder().encode(value);
  if (bytes.length > maxPayloadBytes) {
    throw new RangeError("QR code payload exceeds 2,953 UTF-8 bytes.");
  }

  const code = qrcode(0, "L");
  // Byte mode keeps only the low eight bits of each code unit.
  code.addData(String.fromCharCode(...bytes), "Byte");
  code.make();

  const count = code.getModuleCount();
  const path: string[] = [];
  for (let row = 0; row < count; row += 1) {
    for (let column = 0; column < count; column += 1) {
      if (code.isDark(row, column)) {
        path.push(
          `M${String(column + quietZone)} ${String(row + quietZone)}h1v1h-1z`,
        );
      }
    }
  }

  return { path: path.join(""), count };
}

export function QrCode({
  className,
  render,
  value,
  variant,
  ...props
}: QrCodeProps) {
  const t = useTranslations();
  const { path, count } = useMemo(() => makeSymbol(value), [value]);
  const plate = useRef<HTMLDivElement>(null);
  const [dotSize, setDotSize] = useState<number>();
  const auth = variant === "authenticator";
  const size = count + 2 * quietZone + 1;

  useLayoutEffect(() => {
    const element = plate.current;
    if (!element) return;
    const measure = () => {
      const nominal = Number.parseInt(
        getComputedStyle(element).getPropertyValue("--qr-authenticator-dot"),
        10,
      );
      const available = element.clientWidth - 2 * quietZone * nominal;
      setDotSize(Math.max(1, Math.min(nominal, Math.floor(available / count))));
    };
    measure();
    const resize = new ResizeObserver(measure);
    resize.observe(element);
    window.addEventListener("resize", measure);
    return () => {
      resize.disconnect();
      window.removeEventListener("resize", measure);
    };
  }, [auth, count]);

  const symbol = renderElement(
    "svg",
    mergeProps(
      {
        className: partClassName(styles.symbol, className),
        "data-variant": variant,
        role: "img",
        "aria-label": t("ui.primitives.qrCode.label"),
      },
      props,
      {
        viewBox: auth
          ? `${String(quietZone)} ${String(quietZone)} ${String(count)} ${String(count)}`
          : `-0.5 -0.5 ${String(size)} ${String(size)}`,
        shapeRendering: "crispEdges",
        style: {
          "--qr-code-viewbox-size": `${String(size)}px`,
          "--qr-authenticator-grid": count,
          "--qr-authenticator-rendered-dot":
            dotSize === undefined ? undefined : `${String(dotSize)}px`,
        } as CSSProperties,
        children: <path d={path} />,
      },
    ),
    render,
  );
  return auth ? (
    <div ref={plate} className={styles.authenticatorPlate}>
      {symbol}
    </div>
  ) : (
    symbol
  );
}

type SetupLayout =
  | { variant?: "paired"; defaultOpen?: never }
  | { variant: "phone"; defaultOpen?: boolean };

export interface QrCodeSetupLabels {
  title: string;
  openApp: string;
  scan: string;
  enterCode: string;
  /** The phone's first step. */
  addToApp: string;
  openInApp: string;
  showCode: string;
  scanFromAnotherDevice: string;
  /** Introduces the setup key beside the QR code. */
  cantScan: string;
  /** Introduces the setup key on the phone. */
  enterKey: string;
  copyKey: string;
  symbol: string;
}

type SetupFields = {
  /** Encodes the setup payload and supplies the authenticator link on the phone. */
  value: `otpauth://${string}`;
  /** Contiguous key to copy, displayed in groups of four. */
  setupKey: string;
  /** Render the verification control with the provided step label ID. */
  renderVerification: (labelId: string) => ReactNode;
};

export type QrCodeSetupProps = Omit<PartProps<"div">, "children"> &
  SetupLayout &
  SetupFields & {
    /** Replaces the built-in English step and key text. */
    labels?: Partial<QrCodeSetupLabels>;
  };

function SetupKey({
  value,
  variant,
  labels,
}: {
  value: string;
  variant: "paired" | "phone";
  labels: QrCodeSetupLabels;
}) {
  const selectionRef = useRef<HTMLElement>(null);
  const groups = value.match(/.{1,4}/gu) ?? [];

  return (
    <div className={styles.manual} data-variant={variant}>
      <p className={styles.hint}>
        {variant === "phone" ? labels.enterKey : labels.cantScan}
      </p>
      <div className={styles.keyRow}>
        <div className={styles.keySurface}>
          <code className={styles.key} ref={selectionRef}>
            {groups.map((group, index) => (
              <span key={index}>{group}</span>
            ))}
          </code>
        </div>
        <CopyButton
          aria-label={labels.copyKey}
          text={value}
          selectionRef={selectionRef}
          size="sm"
        />
      </div>
    </div>
  );
}

function Step({
  number,
  label,
  labelId,
  children,
}: {
  number: number;
  label: string;
  labelId?: string;
  children?: ReactNode;
}) {
  const formats = useFormats();
  return (
    <li className={styles.step}>
      <span className={styles.stepNumber} aria-hidden="true">
        {formats.number(number)}
      </span>
      <p id={labelId}>{label}</p>
      {children}
    </li>
  );
}

function SetupContent(
  props: SetupLayout & SetupFields & { labels: QrCodeSetupLabels },
) {
  const { labels } = props;
  const verificationId = useId();
  const symbol = (
    <QrCode
      variant="authenticator"
      value={props.value}
      aria-label={labels.symbol}
    />
  );

  if (props.variant === "phone") {
    return (
      <ol className={styles.steps} role="list">
        <Step number={1} label={labels.addToApp}>
          <Button
            variant="primary"
            size="touch"
            render={<a href={props.value} />}
          >
            {labels.openInApp}
          </Button>
          {symbol}
          <Disclosure
            className={styles.disclosure}
            defaultOpen={props.defaultOpen}
          >
            <DisclosureTrigger className={styles.trigger}>
              {labels.cantScan}
            </DisclosureTrigger>
            <DisclosurePanel>
              <div className={styles.panelContent}>
                <SetupKey
                  value={props.setupKey}
                  variant="phone"
                  labels={labels}
                />
              </div>
            </DisclosurePanel>
          </Disclosure>
        </Step>
        <Step number={2} label={labels.enterCode} labelId={verificationId}>
          <div>{props.renderVerification(verificationId)}</div>
        </Step>
      </ol>
    );
  }

  return (
    <Card className={styles.pairedCard}>
      <h2 className={styles.title}>{labels.title}</h2>
      <ol className={styles.steps} role="list">
        <Step number={1} label={labels.openApp} />
        <Step number={2} label={labels.scan}>
          <div className={styles.pair}>
            <QrCode value={props.value} aria-label={labels.symbol} />
            <SetupKey value={props.setupKey} variant="paired" labels={labels} />
          </div>
        </Step>
        <Step number={3} label={labels.enterCode} labelId={verificationId}>
          <div>{props.renderVerification(verificationId)}</div>
        </Step>
      </ol>
    </Card>
  );
}

export function QrCodeSetup({
  className,
  render,
  value,
  setupKey,
  variant,
  defaultOpen,
  renderVerification,
  labels,
  ...props
}: QrCodeSetupProps) {
  const t = useTranslations();
  const defaultSetupLabels: QrCodeSetupLabels = {
    title: t("ui.compositions.qrCodeSetup.title"),
    openApp: t("ui.compositions.qrCodeSetup.openApp"),
    scan: t("ui.compositions.qrCodeSetup.scan"),
    enterCode: t("ui.compositions.qrCodeSetup.enterCode"),
    addToApp: t("ui.compositions.qrCodeSetup.addToApp", { brand: t("brand") }),
    openInApp: t("ui.compositions.qrCodeSetup.openInApp"),
    showCode: t("ui.compositions.qrCodeSetup.showCode"),
    scanFromAnotherDevice: t(
      "ui.compositions.qrCodeSetup.scanFromAnotherDevice",
    ),
    cantScan: t("ui.compositions.qrCodeSetup.cantScan"),
    enterKey: t("ui.compositions.qrCodeSetup.enterKey"),
    copyKey: t("ui.compositions.qrCodeSetup.copyKey"),
    symbol: t("ui.compositions.qrCodeSetup.symbol"),
  };
  const layout: SetupLayout =
    variant === "phone" ? { variant, defaultOpen } : { variant: "paired" };

  return renderElement(
    "div",
    mergeProps({ className: partClassName(styles.setup, className) }, props, {
      "data-variant": layout.variant,
      children: (
        <SetupContent
          value={value}
          setupKey={setupKey}
          renderVerification={renderVerification}
          labels={{ ...defaultSetupLabels, ...labels }}
          {...layout}
        />
      ),
    }),
    render,
  );
}
