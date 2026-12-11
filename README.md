# Lecoo Control Desktop

**English** · [Русский](README.ru.md)

**Power, charging and lighting controls for your Lecoo laptop, in one window.**

An unofficial Windows x64 desktop interface built with Rust and egui. It does not replace the hardware driver: you need the separately installed [Lecoo Control Center CLI and service](https://github.com/LaVashikk/Lecoo-Control-Center).

![Status screen with battery, power profile, temperature and device information](docs/images/00-status.png)

*Screenshots show demonstration data rendered by the app; they are not captures of a user's desktop.*

## Features

- **At-a-glance status:** battery charge and power source, temperatures, fan speeds, battery health and cycle count. Sensor readings update while the monitoring stream is available.
- **Power profiles:** switch between quiet Silent, balanced Default and Performance. The current profile is indicated in the interface.
- **Battery charging:** choose a preset or set your own charge range to limit charging when the laptop is frequently plugged in.
- **Fans:** control the CPU and GPU fans separately or together, including custom PWM. Hazardous settings require confirmation.
- **Lighting:** adjust keyboard and ring brightness, select breathing presets and separately configure ring behavior while the laptop sleeps.
- **A calm charging indicator:** the optional background watcher sets slow ring breathing when power is connected and turns it off on battery — no flashes or introductory animation.
- **Graphs:** temperature and fan-speed history for the last 1, 5 or 15 minutes. Readings are held only in memory during the current session; missing readings appear as gaps.
- **Windows tray:** open the panel and select a power profile from the notification area. Closing the window exits the panel; the independently enabled ring watcher remains running.
- **Diagnostics:** controller and service information, watcher log and overheating alert.

<details>
<summary><b>More screenshots</b></summary>

**Power profiles** — a short explanation for each mode.

![Three power profiles and the selected mode](docs/images/01-power.png)

**Fans** — independent CPU and GPU controls.

![Fan controls](docs/images/03-fans.png)

**Graphs** — temperatures and fan speeds over time.

![Example temperature and fan-speed graphs](docs/images/07-history.png)

**Ring and charging** — watcher status, startup and log.

![Slow ring breathing on AC power](docs/images/05-ring.png)

</details>

## Compatibility and safety

Tested on **Lecoo N155A, Windows x64, and Lecoo Control Center CLI/service 0.6.0**. Other models are not confirmed; check the [upstream compatibility list](https://github.com/LaVashikk/Lecoo-Control-Center#readme). Do not experiment with manual fan controls: insufficient cooling or turbo mode can cause overheating or damage. **Auto** is the normal choice.

## Installation

1. Check your model against the [upstream compatibility list](https://github.com/LaVashikk/Lecoo-Control-Center#readme). Do not use this app to probe unsupported hardware. This build expects Windows x64 and CLI/service **v0.6.0**.
2. If the underlying Lecoo Control Center is not already installed, download the [CLI v0.6.0 Windows package](https://github.com/LaVashikk/Lecoo-Control-Center/releases/tag/v0.6.0) and follow **that project's** instructions. Installing its service may require administrator rights. Do not reinstall it if it already works.
3. Check connectivity in PowerShell; this command only reads the version:
   ```powershell
   & 'C:\Program Files\LecooControlCenter\lecoo-ctrl.exe' daemon version
   ```
   If the file is absent or the service does not respond, fix the upstream installation first: this app expects the CLI at exactly that path.
4. From this repository's **Releases** page, download `LecooControl-1.2.0-windows-x64.zip` and `SHA256SUMS.txt`. Run `Get-FileHash .\LecooControl-1.2.0-windows-x64.zip -Algorithm SHA256` and compare the result with the checksum file. Extract the archive to a permanent writable folder, for example `%LOCALAPPDATA%\LecooControlDesktop`. Do not run it directly from the ZIP. The portable EXE is **not Authenticode-signed**.
5. Run `LecooControl.exe`. To create a desktop shortcut, use the file's context menu → **Send to** → **Desktop**. For the ring-laptop icon, open the shortcut's **Properties** → **Change Icon** → **Browse** and choose `ring-laptop.ico` beside the extracted EXE. The window normally needs no elevation; individual features depend on the upstream service and your Windows policy.

## Charging ring

Open **«Кольцо и зарядка» → «Включить наблюдателя»** in the Russian-language interface. On AC power, the watcher immediately applies a single slow, dim `sleep` breathing preset; on battery it turns the ring off. This is separate from the laptop's sleep-mode ring setting under **«Подсветка»**. The upstream overheating warning remains independent and is not disabled by this rule.

Enable watcher startup at Windows sign-in separately if desired. Do not move the EXE afterward: the scheduled task points to its path. Manual effects and flashes remain available on the lighting page.

## Updating and removal

Stop the watcher in the ring page and close the window. Save a copy of the old EXE, extract the new archive to the same folder, launch it and start the watcher again if you use it. If moving the app, disable the old startup task and enable it again from the new EXE. To remove the app, disable the watcher and startup task, close the window and delete the app folder. Remove the upstream CLI separately.

## Diagnostics and privacy

- Start with the **«Статус»** page: viewing it does not change hardware settings. For fans, **«Авто»** is the normal mode. Fixed PWM prevents the controller from automatically raising speed; upstream marks turbo as unsafe.
- `LecooControl.exe --diagnose report.txt` reads the current state and writes a local report. Review the report before sharing it.
- The watcher keeps a local log next to the executable. Review logs before posting them publicly.

## Build from source

On Windows x64, install stable Rust (tested with Rust 1.100.1), Git and a native linker. For Rust MSVC, install Visual Studio Build Tools with **Desktop development with C++** and a Windows SDK. For the GNU target, install the `x86_64-pc-windows-gnu` Rust toolchain and MinGW-w64 binutils (`dlltool` and `as`). If PATH contains only the rustup `dlltool` wrapper, point `RUSTFLAGS` to a real MinGW `dlltool` using `-C dlltool=...`. Machine-specific paths are not included in the repository.

```powershell
cargo build --release --locked
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings
```

With the default `CARGO_TARGET_DIR`, the executable is `target\release\LecooControl.exe`. Building does not install the app or stop the watcher. Default tests do not write to the laptop. **Do not add `--ignored`** for routine tests: one explicitly ignored test communicates with the real controller. To inspect layout without writing settings: `target\release\LecooControl.exe --shots .\shots`.

`src/` contains the complete current Rust application; `Cargo.lock` pins the dependencies. The interface itself is currently Russian.

## License

The project's own code and original icon are available under the [MIT license](LICENSE). Third-party components have their own licenses; see `THIRD-PARTY-NOTICES.txt` for notices and the limits of their verification. The upstream Lecoo Control Center CLI and service are a separate project and are not included in this archive.
