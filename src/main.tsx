import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import TaskbarPanel from "./windows/TaskbarPanel";
import DevicePopup from "./windows/DevicePopup";
import PanelMenu from "./windows/PanelMenu";
import "./styles.css";

const view = new URLSearchParams(window.location.search).get("view");

function Root() {
  if (view === "panel") return <TaskbarPanel />;
  if (view === "popup") return <DevicePopup />;
  if (view === "menu") return <PanelMenu />;
  return <App />;
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <Root />
  </React.StrictMode>,
);
