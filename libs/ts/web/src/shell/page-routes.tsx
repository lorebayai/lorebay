"use client";

import { createContext, useContext } from "react";
import { routes, type PageRoutes } from "../routes";

export const PageRoutesContext = createContext<PageRoutes>(routes);
export const usePageRoutes = () => useContext(PageRoutesContext);
