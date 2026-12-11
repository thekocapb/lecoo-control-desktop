# Lecoo Control Desktop 1.2.0 · Windows x64

- A Windows notification-area icon offers Open, Silent, Default, Performance and Exit. Closing the window still exits the panel; the independently enabled ring watcher remains running.
- The ring page distinguishes the current power source, expected ring mode, last service reading, and a live watcher retry after a failed command.
- Session-only graphs show CPU and system temperatures separately from CPU and GPU fan speeds, with 1-, 5-, and 15-minute views. Readings are not stored on disk.

- The ring switches directly to slow, dim breathing (`led breath sleep`, 25% preset) on AC power and turns off on battery. No flashes or intermediate effects. The overheating alert is unchanged.
- If the service fails to apply the ring setting, the watcher retries after five seconds while the same power source is active. It stops retrying after success.
- Selected modes and keyboard focus are visible. Press Esc to cancel a confirmation without executing the command.
- Power profiles, charging and fan controls are grouped by task. Status readings update without moving the mouse.

Download **LecooControl-1.2.0-windows-x64.zip** and compare its SHA-256 with **SHA256SUMS.txt**. Installation and update instructions are included in [English](README.md) and [Russian](README.ru.md). The [upstream CLI and service v0.6.0](https://github.com/LaVashikk/Lecoo-Control-Center/releases/tag/v0.6.0) must be installed separately. This release contains the desktop client, not the upstream CLI.

---

**Русская инструкция:** [README.ru.md](README.ru.md). Кольцо на зарядке медленно дышит, без вспышек; на батарее выключается. CLI и служба устанавливаются отдельно.
