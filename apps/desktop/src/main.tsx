import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "@fontsource-variable/bricolage-grotesque";
import "@fontsource-variable/figtree";
import { App } from "./app/App";
import { installCloseHandler } from "./lib/saveRegistry";
import { initTheme } from "./lib/theme";
import "./index.css";

initTheme();
installCloseHandler();

const root = document.getElementById("root");
if (!root) throw new Error("missing #root element");
createRoot(root).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
