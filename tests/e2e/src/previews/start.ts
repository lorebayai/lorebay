import { startLorebaydWith } from "../lorebayd/start";

export default function startPreviewSeal(): Promise<() => Promise<void>> {
  return startLorebaydWith({
    previewBase: (port) => `http://localhost:${String(port)}`,
    richPreviews: true,
  });
}
