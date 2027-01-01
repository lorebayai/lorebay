"use client";

import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, waitFor } from "storybook/test";
import { Card } from "../../../primitives/card";
import { taskFileMedia } from "../../story-data/task-file-media";
import { fileThumbnailStillUri } from "../../story-data/file-thumbnail-examples";
import { world } from "../../story-data/world";
import {
  ArchiveListingPreview,
  CodeLinesPreview,
  CutNotice,
  ImagePreview,
  PageImagePreview,
  TablePreview,
} from ".";
import styles from "./file-preview.stories.module.css";

const meta = {
  title: "Product/Files/Plain viewers",
  tags: ["rtl"],
} satisfies Meta;
export default meta;

type Story = StoryObj<typeof meta>;
const phone = { viewport: { value: "phone", isRotated: false } };

export const ZoomableImage: Story = {
  render: () => (
    <main className={styles.stage}>
      <ImagePreview
        naturalAspect
        image={<img src={taskFileMedia.photo} alt="Crew launch photograph" />}
      />
    </main>
  ),
  play: async ({ canvas }) => {
    const region = canvas.getByRole("region", { name: "Image preview" });
    const picture = canvas.getByRole("img", { name: "Crew launch photograph" });
    await waitFor(async () => {
      await expect(picture.clientWidth).toBeGreaterThan(0);
      await expect(region.scrollHeight).toBeLessThanOrEqual(
        region.clientHeight + 1,
      );
      await expect(region.scrollWidth).toBeLessThanOrEqual(
        region.clientWidth + 1,
      );
    });
  },
};

export const PageImages: Story = {
  render: () => (
    <main className={styles.stage}>
      <PageImagePreview
        count={4}
        image={(page, strip, label) => (
          <img
            src={`${fileThumbnailStillUri}#page-${String(page)}`}
            loading={strip ? "lazy" : undefined}
            alt={label}
          />
        )}
      />
    </main>
  ),
  play: async ({ canvas, userEvent }) => {
    const next = canvas.queryByRole("button", { name: "Next page" });
    if (next) {
      await userEvent.click(next);
      await expect(canvas.getByRole("img", { name: "Page 2" })).toBeVisible();
    }
    const choose = canvas.getByRole("button", { name: /Choose a page/u });
    await userEvent.click(choose);
    await userEvent.click(canvas.getByRole("button", { name: "Page 4" }));
    await expect(canvas.getByRole("img", { name: "Page 4" })).toBeVisible();
    await userEvent.click(choose);
  },
};

export const PageImagesPhone: Story = {
  ...PageImages,
  globals: phone,
};

const files = world.files.slice(0, 8);
const sheets = [files.slice(0, 4), files.slice(4)].map((rows) => ({
  name: null,
  columns_total: 2,
  rows_total: rows.length,
  rows: rows.map(({ name, size }) => [name, size]),
}));

export const Spreadsheet: Story = {
  render: () => (
    <main className={styles.stage}>
      <TablePreview sheets={sheets} />
    </main>
  ),
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(canvas.getByRole("tab", { name: "Sheet 2" }));
    await expect(canvas.getByRole("table")).toBeVisible();
  },
};

export const ArchiveListing: Story = {
  render: () => (
    <main className={styles.stage}>
      <ArchiveListingPreview
        total={files.length}
        entries={files.map(({ name }, index) => ({
          path: `crew-launch/${name}`,
          kind: "file",
          size: 3824 + index * 585,
        }))}
      />
    </main>
  ),
};

const codeFiles = files.slice(0, 4);

export const NumberedCode: Story = {
  render: () => (
    <main className={styles.stage}>
      <Card className={styles.plainCode}>
        <CodeLinesPreview
          showHidden
          lines={codeFiles.map(({ name }, index) => ({
            number: index + 1,
            spans: [
              { text: "include ", marks: [], token: "keyword" },
              { text: JSON.stringify(name), marks: [], token: "string" },
            ],
          }))}
        />
        <CutNotice
          cut={{
            unit: "lines",
            shown: codeFiles.length,
            total: files.length,
          }}
        />
      </Card>
    </main>
  ),
};
