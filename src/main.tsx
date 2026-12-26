import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import "./index.css";
import { start } from "./store";

const root = document.getElementById("root");
if (!root) throw new Error("Missing root element");
void start();
createRoot(root).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
