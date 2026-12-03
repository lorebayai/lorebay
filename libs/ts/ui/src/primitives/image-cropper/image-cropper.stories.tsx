import type { Meta, StoryObj } from "@storybook/react-vite";
import { ImageCropper } from ".";
import {
  CropCard,
  CropStage,
  ProfileCropExample,
  phonePhoto,
  photoLabel,
  samplePhoto,
  useCropFile,
  useCropToast,
} from "./image-cropper.examples";
import { ToastRegion } from "../toast";
import styles from "./image-cropper-stories.module.css";

const meta = {
  title: "Primitives/ImageCropper",
  component: ImageCropper,
  tags: ["autodocs"],
} satisfies Meta<typeof ImageCropper>;
export default meta;
type Story = StoryObj;

const person = { name: "Elena Ortiz", email: "elena@rowanfield.example" };

export const Photo: Story = {
  render: () => <ProfileCropExample {...person} />,
};
export const Zoomed: Story = {
  render: () => <ProfileCropExample {...person} state="zoomed" />,
};
export const Saved: Story = {
  render: () => <ProfileCropExample {...person} state="saved" />,
};
export const Disabled: Story = {
  render: () => <ProfileCropExample {...person} disabled />,
};
export const LongProfile: Story = {
  render: () => (
    <ProfileCropExample
      name="Maximiliana Oyelaran-Featherstonehaugh"
      email="elena.ortiz.operations.lead-release-coordination@rowanfield.example"
    />
  ),
};

function SquareExample() {
  const { saved, saveFile } = useCropFile();
  return (
    <CropStage
      preview={
        saved && (
          <img
            className={styles.exampleOutput}
            src={saved.src}
            alt="Saved logo"
          />
        )
      }
    >
      <CropCard
        title="Adjust your logo"
        src={samplePhoto.src}
        label="Logo crop"
        variant="square"
        onSave={saveFile}
      />
    </CropStage>
  );
}

export const Square: Story = { render: () => <SquareExample /> };

function PhoneExample({ stickyActions = false }: { stickyActions?: boolean }) {
  const toaster = useCropToast();
  const Frame = stickyActions ? "main" : "div";
  const Heading = stickyActions ? "h1" : "h2";
  return (
    <Frame className={stickyActions ? styles.phoneScroll : styles.phone}>
      <Heading className={styles.phoneTitle}>Adjust photo</Heading>
      <ImageCropper
        size="phone"
        src={samplePhoto.src}
        label={photoLabel}
        initialFrame={phonePhoto}
        stickyActions={stickyActions}
        onSave={() => {
          toaster.success("Photo saved");
        }}
      />
      <ToastRegion toaster={toaster} variant="phone" />
    </Frame>
  );
}

export const OnAPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <PhoneExample />,
};

export const PinnedActionsOnPhone: Story = {
  ...OnAPhone,
  render: () => <PhoneExample stickyActions />,
};

export const UnreadableImage: Story = {
  render: () => (
    <CropStage>
      <CropCard
        title="Adjust your photo"
        src="data:image/png;base64,AA=="
        label={photoLabel}
        onSave={() => undefined}
      />
    </CropStage>
  ),
};
