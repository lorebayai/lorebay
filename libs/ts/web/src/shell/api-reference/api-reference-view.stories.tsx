import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, within } from "storybook/test";
import {
  emptyApiReference,
  longPathsApiReference,
  sampleApiBase,
  sampleApiReference,
} from "../../sample/api-reference";
import { ApiReferenceView } from "./api-reference-view";

const meta = {
  title: "Shell/API reference",
  component: ApiReferenceView,
  parameters: { layout: "fullscreen" },
  args: {
    apiBase: sampleApiBase,
    backHref: "/",
    state: "ready",
    document: sampleApiReference,
  },
} satisfies Meta<typeof ApiReferenceView>;

export default meta;
type Story = StoryObj<typeof meta>;

export const ApiReference: Story = {
  name: "API reference",
};

export const ApiReferencePhone: Story = {
  name: "API reference on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SearchNoMatches: Story = {
  name: "Search with no matches",
  play: async ({ canvas, userEvent }) => {
    const search = canvas.getAllByRole("searchbox", {
      name: "Search routes",
    })[0];
    if (!search) throw new Error("Missing search field");
    await userEvent.type(search, "no-such-route");
    await expect(canvas.getByText("No routes match this search")).toBeVisible();
    const main = within(canvas.getByRole("main"));
    await userEvent.click(
      main.getByRole("button", {
        name: "Clear search",
      }),
    );
    await expect(main.getByText("/v1/discovery")).toBeVisible();
    await expect(search).toHaveFocus();
  },
};

export const SearchNoMatchesPhone: Story = {
  name: "Search with no matches on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  play: async ({ canvas, userEvent }) => {
    const search = canvas.getByRole("searchbox", { name: "Search routes" });
    await userEvent.type(search, "no-such-route");
    const empty = canvas.getByText("No routes match this search");
    await expect(empty).toBeVisible();
    const panel = empty.parentElement;
    if (!panel) throw new Error("Missing empty state panel");
    await userEvent.click(
      within(panel).getByRole("button", { name: "Clear search" }),
    );
    await expect(
      within(canvas.getByRole("main")).getByText("/v1/discovery"),
    ).toBeVisible();
    await expect(search).toHaveFocus();
  },
};

export const Loading: Story = {
  name: "Loading",
  args: { state: "loading" },
};

export const ErrorState: Story = {
  name: "Error",
  args: {
    state: "error",
    onRetry: () => undefined,
  },
};

export const EmptyDocument: Story = {
  name: "Empty document",
  args: {
    state: "ready",
    document: emptyApiReference,
  },
};

export const LongPaths: Story = {
  name: "Long paths",
  args: {
    state: "ready",
    document: longPathsApiReference,
  },
  play: async ({ canvas }) => {
    const nav = canvas.getByRole("navigation", { name: "Public routes" });
    await expect(
      within(nav).getByText(
        (_, element) =>
          element?.tagName === "P" &&
          element.textContent === "/v1/namespaces/{namespace}",
      ),
    ).toBeVisible();
    const links = within(nav).getAllByRole("link");
    await expect(links).toHaveLength(10);
    const seen = new Set<string>();
    for (const link of links) {
      const text = link.textContent;
      await expect(text).toContain("/v1/namespaces/{namespace}/");
      await expect(seen.has(text)).toBe(false);
      seen.add(text);
      await expect(link.scrollWidth <= link.clientWidth).toBe(true);
    }
  },
};

export const LongPathsPhone: Story = {
  name: "Long paths on a phone",
  args: {
    state: "ready",
    document: longPathsApiReference,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: async ({ canvas }) => {
    const main = within(canvas.getByRole("main"));
    await expect(
      main.getByText("/v1/namespaces/{namespace}/agents/{agent}/session-start"),
    ).toBeVisible();
    await expect(
      main.getByText(
        "/v1/namespaces/{namespace}/spaces/{space}/agents/{agent}",
      ),
    ).toBeVisible();
  },
};
