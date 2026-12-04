import { longOrganization } from "../story-data/scenario-cast";
import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  ChevronDown,
  House,
  Inbox,
  Layers,
  Newspaper,
  Search,
} from "lucide-react";
import { useEffect, useId, useState } from "react";
import { AppShell } from "../../blocks/shell/app-shell";
import { TopBar } from "../../blocks/shell/top-bar";
import { Icon } from "../../icon";
import { Button } from "../../primitives/button";
import {
  Dialog,
  DialogBackdrop,
  DialogContent,
  DialogTitle,
  DialogTrigger,
} from "../../primitives/dialog";
import { FileInput, type FileInputImage } from "../../primitives/file-input";
import { photoLabels } from "../../primitives/file-input/file-input.examples";
import { IconButton } from "../../primitives/icon-button";
import {
  ImageCropper,
  type ImageCropperCrop,
} from "../../primitives/image-cropper";
import {
  CropCard,
  CropStage,
  DraftCrop,
  ProfileCropExample,
  phonePhoto,
  photoLabel,
  samplePhoto,
  useCropFile,
  useCropToast,
} from "../../primitives/image-cropper/image-cropper.examples";
import appShellStage from "../../blocks/shell/app-shell/app-shell-stories.module.css";
import { cx } from "../../styles/cx";
import styles from "../../primitives/image-cropper/image-cropper-stories.module.css";
import { Tile } from "../../primitives/tile";
import { ToastRegion } from "../../primitives/toast";
import { PhoneStoryShell } from "../story-data/phone-story-shell";
import { world } from "../story-data/world";

const meta = { title: "Product/Compositions/ImageCropper" } satisfies Meta;
export default meta;
type Story = StoryObj<typeof meta>;

const organization = {
  name: world.org.name,
  width: 600,
  height: 400,
  mark: [180, 200, 240] as const,
  path: "M130 270 180 130 230 270M148 222h64",
  strokeWidth: 22,
  textX: 300,
  textY: 232,
  textSize: 92,
  word: "rowanfield",
};
const international = {
  name: longOrganization.name,
  width: 960,
  height: 240,
  mark: [130, 120, 190] as const,
  path: "M90 175 130 65 170 175M104 138h52",
  strokeWidth: 16,
  textX: 230,
  textY: 142,
  textSize: 60,
  word: "Rowanfield Holdings Intl",
};

function useLogo(logo: typeof organization | typeof international) {
  const [src, setSrc] = useState("");
  useEffect(() => {
    const root = document.documentElement;
    const canvas = document.createElement("canvas");
    canvas.width = logo.width;
    canvas.height = logo.height;
    const art = canvas.getContext("2d");
    if (!art) return;

    const fontFamily = getComputedStyle(root).getPropertyValue(
      "--font-instrument-sans",
    );
    const font = `600 ${String(logo.textSize)}px ${fontFamily}`;
    const mark = new Path2D(logo.path);
    let active = true;
    function paint() {
      if (!active || !art) return;
      const theme = getComputedStyle(root);
      const foreground = theme
        .getPropertyValue("--color-inverse-on-surface")
        .trim();
      art.fillStyle = theme.getPropertyValue("--color-inverse-surface").trim();
      art.fillRect(0, 0, logo.width, logo.height);
      art.strokeStyle = foreground;
      art.lineWidth = logo.strokeWidth;
      art.lineCap = "round";
      art.lineJoin = "round";
      art.stroke(mark);
      art.fillStyle = foreground;
      art.font = font;
      art.fillText(logo.word, logo.textX, logo.textY);
      setSrc(canvas.toDataURL());
    }
    const observer = new MutationObserver(paint);
    void document.fonts.load(font).then(() => {
      if (!active) return;
      paint();
      observer.observe(root, {
        attributes: true,
        attributeFilter: ["data-theme"],
      });
    }, paint);
    return () => {
      active = false;
      observer.disconnect();
    };
  }, [logo]);
  return src;
}

const areas = [
  { id: "home", label: "Home", icon: House, current: true },
  { id: "inbox", label: "Inbox", icon: Inbox, count: 3 },
  { id: "feed", label: "Feed", icon: Newspaper },
  { id: "spaces", label: "Spaces", icon: Layers, changed: true },
];

function OrganizationCrop({
  worst = false,
  fit = false,
}: {
  worst?: boolean;
  fit?: boolean;
}) {
  const logo = worst ? international : organization;
  const src = useLogo(logo);
  const [crop, setCrop] = useState<ImageCropperCrop>();
  const [committed, setCommitted] = useState<ImageCropperCrop>();
  const { saved, saveFile } = useCropFile();
  const toaster = useCropToast();
  const [centerX, centerY, span] = logo.mark;
  const scale = Math.max(1, ((248 / 288) * logo.height) / span) / logo.height;
  const initialFrame = fit
    ? undefined
    : {
        zoom: scale * logo.height,
        x: (logo.width / 2 - centerX) * scale,
        y: (logo.height / 2 - centerY) * scale,
      };
  const showOutput =
    saved &&
    crop &&
    committed &&
    crop.x === committed.x &&
    crop.y === committed.y &&
    crop.size === committed.size;

  function tile(phone: boolean) {
    return (
      <Tile
        tone="inverse"
        letter="A"
        size={phone ? "phone" : "lg"}
        className={phone ? styles.logoTile : styles.railTile}
        render={(props) => (
          <span {...props}>
            {showOutput ? (
              <img className={styles.savedLogo} src={saved.src} alt="" />
            ) : (
              <DraftCrop
                src={src}
                crop={crop}
                width={logo.width}
                height={logo.height}
              />
            )}
          </span>
        )}
      />
    );
  }

  return (
    <>
      <CropStage
        preview={
          <>
            <p className={styles.caption}>In the rail</p>
            <div className={styles.railPreview} inert>
              <AppShell
                areas={areas}
                phoneTabs={[]}
                breadcrumb={null}
                namespaceMenu={tile(false)}
                phoneIdentity={() => null}
                search={() => null}
                className={cx(appShellStage.stage, styles.previewShell)}
              >
                {null}
              </AppShell>
            </div>
            <p className={styles.caption}>On a phone</p>
            <div className={styles.phonePreview} inert>
              <TopBar
                variant="shell"
                className={styles.previewHeader}
                start={
                  <div className={styles.org}>
                    {tile(true)}
                    <b className={styles.orgName}>{logo.name}</b>
                    <Icon icon={ChevronDown} size="sm" />
                  </div>
                }
                end={<IconButton icon={Search} label="Search" />}
              />
            </div>
          </>
        }
      >
        {src && (
          <CropCard
            title="Adjust your logo"
            label="Logo crop. Drag or use the arrow keys to move it. Use plus and minus to zoom."
            src={src}
            name="rowanfield-logo.png"
            variant="square"
            initialFrame={initialFrame}
            onCropChange={setCrop}
            onSave={(file, selected) => {
              saveFile(file);
              setCommitted(selected);
              toaster.success("Logo saved");
            }}
          />
        )}
      </CropStage>
      <ToastRegion toaster={toaster} />
    </>
  );
}

function PhoneCrop() {
  const toaster = useCropToast();
  return (
    <div className={styles.phone}>
      <PhoneStoryShell
        push={{ back: "Profile", title: "Adjust photo" }}
        tab="Me"
      >
        <ImageCropper
          className={styles.phoneCrop}
          src={samplePhoto.src}
          name={samplePhoto.name}
          label={photoLabel}
          size="phone"
          initialFrame={phonePhoto}
          onSave={() => {
            toaster.success("Photo saved");
          }}
        />
      </PhoneStoryShell>
      <ToastRegion toaster={toaster} variant="phone" />
    </div>
  );
}

function AdjustFromFileInput() {
  const [open, setOpen] = useState(false);
  const [input, setInput] = useState<FileInputImage | null>(samplePhoto);
  const [usingCrop, setUsingCrop] = useState(false);
  const { saved, saveFile } = useCropFile();
  const toaster = useCropToast();
  const id = useId();

  return (
    <>
      <CropStage>
        <Dialog open={open} onOpenChange={setOpen}>
          <FileInput
            labels={photoLabels}
            label={world.me.name}
            value={usingCrop ? (saved ?? null) : input}
            onValueChange={(value) => {
              setUsingCrop(false);
              setInput(value);
            }}
            renderAdjust={({ src, image }) => (
              <>
                <DialogTrigger render={<Button variant="ghost" />}>
                  Adjust
                </DialogTrigger>
                <DialogBackdrop />
                <DialogContent
                  className={styles.modal}
                  initialFocus={() =>
                    document
                      .getElementById(id)
                      ?.querySelector<HTMLElement>(
                        "[role=group][tabindex='0']",
                      ) ?? null
                  }
                >
                  <DialogTitle className={styles.modalTitle}>
                    Adjust your photo
                  </DialogTitle>
                  {open && (
                    <ImageCropper
                      id={id}
                      src={src}
                      name={image.name}
                      label={photoLabel}
                      onCancel={() => {
                        setOpen(false);
                      }}
                      onSave={(file) => {
                        saveFile(file);
                        setUsingCrop(true);
                        setOpen(false);
                        toaster.success("Photo saved");
                      }}
                    />
                  )}
                </DialogContent>
              </>
            )}
          />
        </Dialog>
      </CropStage>
      <ToastRegion toaster={toaster} />
    </>
  );
}

export const Profile: Story = {
  render: () => <ProfileCropExample {...world.me} />,
};
export const ProfileZoomed: Story = {
  render: () => <ProfileCropExample {...world.me} state="zoomed" />,
};
export const ProfileSaved: Story = {
  render: () => <ProfileCropExample {...world.me} state="saved" />,
};
export const Organization: Story = { render: () => <OrganizationCrop /> };
export const OrganizationFit: Story = {
  render: () => <OrganizationCrop fit />,
};
export const OrganizationWorstCase: Story = {
  render: () => <OrganizationCrop worst />,
};
export const OnAPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <PhoneCrop />,
};
export const AdjustPhoto: Story = { render: () => <AdjustFromFileInput /> };
