import { invoke } from "@tauri-apps/api/core";
import { useEffect } from "react";

const SIDEBAR_VISIBLE_WIDTH = 280.0;  // Where the webview starts when sidebar is open
const MINIDOCK_WIDTH        = 60.0;   //Where the webview starts when closed
const TOOLBAR_HEIGHT        = 40.0;   //Height of the top address bar

export function useSidebarBounds(sidebarOpen: boolean) {
  useEffect(() => {
    invoke("set_sidebar_state", {
      open: sidebarOpen,
      sidebarVisibleWidth: SIDEBAR_VISIBLE_WIDTH,
      minidockWidth: MINIDOCK_WIDTH,
      toolbarHeight: TOOLBAR_HEIGHT,
    }).catch(console.error);
  }, [sidebarOpen]);

  useEffect(() => {
    const handleResize = () => {
      invoke("sync_webview_bounds", {
        sidebarOpen: sidebarOpen,
        sidebarVisibleWidth: SIDEBAR_VISIBLE_WIDTH,
        minidockWidth: MINIDOCK_WIDTH,
        toolbarHeight: TOOLBAR_HEIGHT,
      }).catch(console.error);
    };

    window.addEventListener("resize", handleResize);
    return () => window.removeEventListener("resize", handleResize);
  }, [sidebarOpen]);
}