import React from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import "./style.css";
import "./midnight.css";
import "./v1-layout.css";
import "./market-brief.css";
import "./desktop-fit.css";
import "./terminal-polish.css";
import "./broker-market.css";

createRoot(document.getElementById("root")!).render(<React.StrictMode><App /></React.StrictMode>);
