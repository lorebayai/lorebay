import type { Meta, StoryObj } from "@storybook/react-vite";
import type { ReactNode } from "react";
import { VisuallyHidden } from "../visually-hidden";
import { FileInput } from "./index";
import { LogoExample, PhotoExample, photoLabels } from "./file-input.examples";
import styles from "./file-input-stories.module.css";

const meta = {
  title: "Primitives/FileInput",
  component: FileInput,
  tags: ["autodocs"],
} satisfies Meta;

export default meta;
type Story = StoryObj;

const wrongType =
  "crew-launch-preview.key is a Keynote file. Use PNG, JPG or WebP.";
const tooLarge = "Q4-board-photo.png is 12 MB. Use one up to 5 MB.";

function Stage({ children }: { children: ReactNode }) {
  return (
    <main className={styles.stage}>
      <div className={styles.primitiveSurface}>{children}</div>
    </main>
  );
}

export const Photo: Story = {
  render: () => (
    <Stage>
      <PhotoExample />
    </Stage>
  ),
};

export const PhotoDragOver: Story = {
  ...Photo,
  play: ({ canvasElement }) => {
    showDragOver(canvasElement);
  },
};

export const PhotoUploading: Story = {
  render: () => (
    <Stage>
      <PhotoExample state="uploading" />
    </Stage>
  ),
};

export const PhotoIndeterminate: Story = {
  render: () => (
    <Stage>
      <PhotoExample state="uploading" indeterminate />
    </Stage>
  ),
};

export const PhotoNoConnection: Story = {
  render: () => (
    <Stage>
      <PhotoExample
        state="uploaded"
        initialError="No connection"
        retryable
      />
    </Stage>
  ),
};

export const PhotoFailed: Story = {
  render: () => (
    <Stage>
      <PhotoExample
        state="uploaded"
        initialError="Couldn’t be sent"
        retryable
      />
    </Stage>
  ),
};

export const PhotoTooBig: Story = {
  render: () => (
    <Stage>
      <PhotoExample state="uploaded" initialError="Too big" />
    </Stage>
  ),
};

export const PhotoUploaded: Story = {
  render: () => (
    <Stage>
      <PhotoExample state="uploaded" />
    </Stage>
  ),
};

export const WrongType: Story = {
  render: () => (
    <Stage>
      <PhotoExample initialError={wrongType} />
    </Stage>
  ),
};

export const TooLarge: Story = {
  render: () => (
    <Stage>
      <PhotoExample initialError={tooLarge} />
    </Stage>
  ),
};

export const Logo: Story = {
  render: () => (
    <Stage>
      <LogoExample />
    </Stage>
  ),
};

export const LogoDragOver: Story = {
  ...Logo,
  play: ({ canvasElement }) => {
    showDragOver(canvasElement);
  },
};

export const LogoUploading: Story = {
  render: () => (
    <Stage>
      <LogoExample state="uploading" />
    </Stage>
  ),
};

export const LogoIndeterminate: Story = {
  render: () => (
    <Stage>
      <LogoExample state="uploading" indeterminate />
    </Stage>
  ),
};

export const LogoNoConnection: Story = {
  render: () => (
    <Stage>
      <LogoExample
        state="uploaded"
        initialError="No connection"
        retryable
      />
    </Stage>
  ),
};

export const LogoFailed: Story = {
  render: () => (
    <Stage>
      <LogoExample
        state="uploaded"
        initialError="Couldn’t be sent"
        retryable
      />
    </Stage>
  ),
};

export const LogoTooBig: Story = {
  render: () => (
    <Stage>
      <LogoExample state="uploaded" initialError="Too big" />
    </Stage>
  ),
};

export const LogoLongGermanPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <main className={styles.phonePreview}>
      <LogoExample
        state="uploaded"
        size="phone"
        worst
        retryable
        initialError="Keine Verbindung zum Internet"
        customLabels={{
          retry: "Erneut senden",
          remove: "Entfernen",
          uploading: "Wird gerade gesendet",
        }}
      />
    </main>
  ),
};

export const LogoUploaded: Story = {
  render: () => (
    <Stage>
      <LogoExample state="uploaded" />
    </Stage>
  ),
};

export const LogoError: Story = {
  render: () => (
    <Stage>
      <LogoExample initialError={wrongType} />
    </Stage>
  ),
};

export const OnAPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <main className={styles.phonePreview}>
      <PhotoExample size="phone" />
    </main>
  ),
};

export const Disabled: Story = {
  render: () => (
    <Stage>
      <div className={styles.form}>
        <PhotoExample disabled />
        <LogoExample disabled />
      </div>
    </Stage>
  ),
};

export const WorstCase: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <Stage>
      <div className={styles.form}>
        <PhotoExample
          label="Maximiliana Oyelaran-Featherstonehaugh"
          initialError="q4-vendor-payments-reconciliation-final-final-v7-signed.pdf is a PDF file. Use PNG, JPG or WebP."
        />
        <LogoExample state="uploaded" worst />
      </div>
    </Stage>
  ),
};

export const WorstCaseTooLarge: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <Stage>
      <PhotoExample
        label="Maximiliana Oyelaran-Featherstonehaugh"
        initialError="IMG_20251121_154455_HDR_portrait_mode_edited_final_v2.jpg is 49 MB. Use one up to 5 MB."
      />
    </Stage>
  ),
};

function showDragOver(canvasElement: HTMLElement) {
  const dataTransfer = new DataTransfer();
  dataTransfer.items.add(new File([], "portrait.png", { type: "image/png" }));
  canvasElement
    .querySelector('[data-slot="file-input-dropzone"]')
    ?.dispatchEvent(
      new DragEvent("dragenter", {
        bubbles: true,
        cancelable: true,
        dataTransfer,
      }),
    );
}

export const FilledPhotoFallback: Story = {
  render: () => (
    <Stage>
      <VisuallyHidden render={<h1 />}>Profile photo fallback</VisuallyHidden>
      <FileInput
        labels={photoLabels}
        label={"Наталья Александровна Соколова"}
        fallbackAppearance="filled"
      />
    </Stage>
  ),
};

export const FilledPhotoFallbackOnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <Stage>
      <VisuallyHidden render={<h1 />}>Profile photo fallback</VisuallyHidden>
      <FileInput
        labels={photoLabels}
        label={"Наталья Александровна Соколова"}
        fallbackAppearance="filled"
        size="phone"
      />
    </Stage>
  ),
};
