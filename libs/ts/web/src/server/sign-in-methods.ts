import "server-only";

import { cache } from "react";

import { listIdentities } from "../api/accounts";
import { call } from "./caller";

export const readSignInMethods = cache(() => call(listIdentities, {}));
