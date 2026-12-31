import { withAreas } from "../messages";
import { FileRoute, type FileRouteParams } from "./file";

function FilePanel({ params }: { params: Promise<FileRouteParams> }) {
  return <FileRoute params={params} layout="panel" />;
}

export default withAreas(
  [
    "comments",
    "files",
    "goals",
    "knowledge",
    "ui.knowledgeParts",
    "spaces",
    "tasks",
    "ui.diffView",
  ],
  FilePanel,
);
