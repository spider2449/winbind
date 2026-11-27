# Multi-monitor workspace layout restore

## User workflow

Add a Workspace page to WinBind. The user arranges their desktop, selects which open windows to include, and saves the layout under a name such as “Coding” or “Presentation.” Later, the user selects the snapshot, previews which windows will move and where, and applies it. The result lists the windows that moved and explains any that were skipped or adjusted. An Undo action restores the windows changed by the most recent apply.

The first release targets already-open top-level application windows on Windows 10 and 11. It covers extended desktops, mixed display scaling, changed resolutions, and layouts saved with an external display that is currently disconnected. App launching, hotkeys, automatic restore on display changes, virtual desktop placement, and restoring Windows Snap groups are follow-up work.

## Design

- **Window inventory.** Extract the common top-level window discovery and executable identity code from the Dock. Keep the Dock’s selection and grouping rules at its call site. Workspace records an executable path, window class, and title when available. The stored snapshot is independent of process and window handles. Live operations retain the handle, process identity, and window identity and revalidate them just before changing placement.
- **Window matching.** Match the executable using the repository’s existing path comparison. Within each application, use class and title to resolve one-to-one matches. Show all candidates when the evidence is insufficient, such as two browser windows with the same title. Apply only unambiguous matches and explicit selections. Recheck assignments when the live window inventory changes between preview and apply.
- **Display mapping.** Join display paths and device identities from `QueryDisplayConfig` and `DisplayConfigGetDeviceInfo` with the live monitor bounds and work areas. Prefer an unambiguous device match. Flag unresolved assignments and preview a fallback to the current primary monitor before applying. Use monitor enumeration for geometry when display device information is unavailable. [QueryDisplayConfig](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-querydisplayconfig) · [DisplayConfigGetDeviceInfo](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-displayconfiggetdeviceinfo)
- **Placement.** Save the normal window rectangle relative to the source monitor’s work area and save the window state separately. Compute the target rectangle in the current work area, then keep the title bar reachable. Handle negative desktop coordinates and mixed DPI in a per-monitor-aware Win32 adapter. Convert `WINDOWPLACEMENT` workspace coordinates explicitly at the adapter boundary and preserve maximized and minimized states. Read back the result and report any difference imposed by Windows or the target application. [WINDOWPLACEMENT](https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-windowplacement)
- **Restore and undo.** Build the preview from a snapshot of the windows and displays. Reject a stale plan and refresh the preview if the display topology or work areas change before apply. Run one placement job at a time off the UI thread, with bounded verification for cross-process requests. Capture each window’s prior placement before requesting a change and retain undo entries for confirmed changes. When undoing, check the live identity, post-apply placement, and current work area to avoid overriding windows that the user has moved or closed.
- **Storage.** Use versioned JSON with atomic writes under `%LOCALAPPDATA%\WinBind\Workspaces`. Keep window matching and layout calculations independent of the Win32 adapter so they can be exercised with synthetic window and display inventories.

## Implementation order

1. Prototype capture and round-trip placement with normal, minimized, and maximized windows on mixed-DPI monitors. Check workspace coordinate conversion with a top or left taskbar and with the Dock AppBar enabled.
2. Implement the inventory, snapshot format, display mapping, and one-to-one window matching. Verify that the Dock continues to list and group the same windows.
3. Add the Workspace page for capture, preview, and explicit candidate selection. Add background apply, per-window results, and undo.
4. Run automated matching and geometry checks, then verify placement and undo on Windows 10 and 11.

## Acceptance criteria

- Save a dual-monitor layout, restart WinBind, and restore the selected windows to their original work-area positions and states. Repeat apply and verify that positions do not drift.
- Restore after changing scale or resolution, moving a monitor to the left of the primary, and disconnecting an external monitor. The preview identifies fallback destinations, and the restored title bars are reachable.
- Restore the correct instances when several windows share an executable. Identical candidates require a selection, and each live window can be assigned to at most one saved window.
- Toggle the Dock or move the native taskbar between preview and apply. A stale plan refreshes before any window moves. Restored maximized windows respect the current work area.
- Close a target while applying and exercise an application with a minimum window size. The result reports the affected windows separately. Undo restores the changed windows that are still eligible and reports any it skips.
