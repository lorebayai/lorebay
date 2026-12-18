import { FileRoute, type FileRouteParams } from "./file";

export default function FilePanel({
  params,
}: {
  params: Promise<FileRouteParams>;
}) {
  return <FileRoute params={params} layout="panel" />;
}
