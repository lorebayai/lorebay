import { withAreas } from "../messages";
import { FileRoute, type FileRouteParams } from "./file";

function FilePanel({ params }: { params: Promise<FileRouteParams> }) {
  return <FileRoute params={params} layout="panel" />;
}

export default withAreas(
  [
    "ui.charts",
    "web.comments",
    "ui.diffView",
    "files",
    "ui.goalChecks",
    "goals",
    "knowledge",
    "spaces",
    "web.tasks",
  ],
  FilePanel,
);
