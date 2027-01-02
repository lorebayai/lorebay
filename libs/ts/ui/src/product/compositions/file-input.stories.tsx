import { longOrganization } from "../story-data/scenario-cast";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { Building2, User } from "lucide-react";
import type { ReactNode } from "react";
import { Card } from "../../primitives/card";
import { Field, FieldLabel } from "../../primitives/field";
import { Input } from "../../primitives/input";
import {
  LogoExample,
  PhotoExample,
  type PhotoExampleProps,
} from "../../primitives/file-input/file-input.examples";
import styles from "../../primitives/file-input/file-input-stories.module.css";
import { Tray, TrayHeader } from "../../primitives/tray";
import { PhoneStoryShell } from "../story-data/phone-story-shell";
import { world } from "../story-data/world";

const meta = { title: "Product/Compositions/FileInput" } satisfies Meta;
export default meta;
type Story = StoryObj<typeof meta>;

function Stage({
  organization = false,
  children,
}: {
  organization?: boolean;
  children: ReactNode;
}) {
  return (
    <main className={styles.stage}>
      <Tray>
        <TrayHeader
          icon={organization ? Building2 : User}
          heading={<h2>{organization ? "Organization" : "Your profile"}</h2>}
        />
        <Card className={styles.sheet}>{children}</Card>
      </Tray>
    </main>
  );
}

function PhotoStage(props: PhotoExampleProps) {
  return (
    <Stage>
      <PhotoExample label={world.me.name} {...props} />
    </Stage>
  );
}

function Organization({
  uploaded = false,
  uploading = false,
  error,
  retryable = false,
  worst = false,
}: {
  uploaded?: boolean;
  uploading?: boolean;
  error?: string;
  retryable?: boolean;
  worst?: boolean;
}) {
  return (
    <Stage organization>
      <div className={styles.form}>
        <Field className={styles.nameField}>
          <FieldLabel>Name</FieldLabel>
          <Input
            autoComplete="organization"
            defaultValue={worst ? longOrganization.name : world.org.name}
          />
        </Field>
        <LogoExample
          state={uploading ? "uploading" : uploaded ? "uploaded" : undefined}
          initialError={error}
          retryable={retryable}
          worst={worst}
        />
      </div>
    </Stage>
  );
}

export const Profile: Story = { render: () => <PhotoStage /> };

export const ProfileUploading: Story = {
  render: () => <PhotoStage state="uploading" />,
};

export const ProfileUploaded: Story = {
  render: () => <PhotoStage state="uploaded" />,
};

export const ProfileError: Story = {
  render: () => (
    <PhotoStage initialError="crew-launch-preview.key is a Keynote file. Use PNG, JPG or WebP." />
  ),
};

export const OrganizationEmpty: Story = { render: () => <Organization /> };

export const OrganizationUploading: Story = {
  render: () => <Organization uploading />,
};

export const OrganizationNoConnection: Story = {
  render: () => (
    <Organization uploaded error="No connection" retryable />
  ),
};

export const OrganizationUploaded: Story = {
  render: () => <Organization uploaded />,
};

export const OrganizationWorstCase: Story = {
  render: () => <Organization uploaded worst />,
};

export const OnAPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <div className={styles.phoneShell}>
      <PhoneStoryShell push={{ back: "Me", title: "Profile" }} tab="Me">
        <div className={styles.phoneContent}>
          <PhotoExample label={world.me.name} size="phone" />
          <Field>
            <FieldLabel>Name</FieldLabel>
            <Input autoComplete="name" defaultValue={world.me.name} />
          </Field>
        </div>
      </PhoneStoryShell>
    </div>
  ),
};
