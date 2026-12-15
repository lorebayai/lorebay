import "server-only";

import { host } from "@host";
import { cache } from "react";
import { createPageRoutes } from "../routes";

export const readPageRoutes = cache(() => createPageRoutes(host.routes));
