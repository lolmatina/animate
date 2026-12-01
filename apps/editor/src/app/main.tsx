import "./styles/index.css";

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { RouterProvider } from "react-router/dom";

import { TooltipProvider } from "@/shared/ui";

import { router } from "./router";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <TooltipProvider delayDuration={500}>
      <RouterProvider router={router} />
    </TooltipProvider>
  </StrictMode>,
);
