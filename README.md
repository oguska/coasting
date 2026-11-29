# coastingVI | xmem

A **Linux AMD** unified-memory fork of [VIctory-xmem](https://github.com/lobomfz/VIctory-xmem) (built on [VIctory](https://github.com/Marvisak/VIctory)), tuned for RDNA 4 (RX 9070 XT / Mesa RADV 26.3.1), **Proton**, VRAM headroom, streaming stability, and desktop UX.

### How it works on Linux
- Everything runs natively on **Linux** using **Proton** (e.g. `proton-cachyos-slr` or `GE-Proton`) + an isolated, patched **Linux Mesa RADV** Vulkan driver (`patches/mesa.patch`).
- `setup.sh` cross-compiles `victory.exe` locally on Linux (`x86_64-pc-windows-msvc` via `clang-cl` + `lld-link` + `xwin`) so Proton can load the console executable (`game_scarlett_master.exe`) in the same Win32 address space and route D3D12 through `vkd3d-proton` → patched Linux RADV.
- The patched RADV driver maps title graphics memory directly into GPU virtual address space so buffers and textures are read in place instead of copied across PCIe every frame (`0.0 ms` GPU→CPU copy-back, `0.1–0.2 MB/frame` buffer copies).

**No game files, compiled binaries, saves, or proprietary DLLs are included.** Bring your own dump.

---

## Media (Not made by the creator of this repository)
https://fluxerusercontent.com/attachments/1574902218266517504/1576256289539883008/image.png?ex=6b0c4290&is=6b0af110&hm=52ed1e3c417a7a616bfd8f37511b565b8913117e724390ce1aff7196fcab43ca

https://fluxerusercontent.com/attachments/1574902218266517504/1576256394884034560/image.png?ex=6b0c42a9&is=6b0af129&hm=689d40f489cc12a793d8f52d6a86fd9e15ed1b8ac535685d1a49fd6736464981

https://dai.ly/k3zCy3ZLP40qDINcoCS
(Freezes on the video are from screenshare, gameplay was smooth with no stutters)

---

## Test Machine & Observed Performance

### Test Hardware (Reference Setup)
| Component | Specification |
|-----------|---------------|
| **OS / Kernel** | CachyOS Linux (`7.3.5-2-cachyos`) |
| **CPU** | Intel Core i7-13700KF (16 cores / 16 threads, HT off — 8P + 8E) |
| **RAM** | 32 GiB DDR5 (31 GiB usable) |
| **GPU** | AMD Radeon RX 9070 XT 16 GB (RDNA 4 / `GFX1201`, **ReBAR enabled**) |
| **Runtime** | **Proton** (`proton-cachyos-slr`, `WINEFSYNC=1`), `vkd3d-proton`, patched Mesa RADV `26.3.1` (`patches/mesa.patch`, `RADV_LAZY_L2_WRITEBACK=1`) |
| **Build & Settings** | **Release build** (`-C target-cpu=x86-64-v3`), `2560x1440` UI (`VICTORY_OUTPUT=2560x1440`), Xbox Series X profile, RT OFF, Frame Gen OFF, `VICTORY_NAN_GUARD=1 VICTORY_EARLY_DEPTH=1`, dense city save |

### Measured Results (Dense City Gameplay)
- **Median FPS**: **39.5 FPS** (`N=52` intervals: **min 26.4**, **p10 33.8**, **median 39.5**, **p90 46.2**, **max 124.2 FPS**; lighter/stationary scene: **46.1 FPS** median).
- **VRAM Usage**: **12.0 – 12.3 GiB / 15.4 GiB** (~78–80% steady state, >3 GiB headroom, **0** texture `no-room` stalls, **0** crashes / GPUVM faults).
- **Unified Memory Overhead**: **0.0 ms** GPU→CPU copy-back, **0.1–0.2 MB/frame** buffer copies.

---

## Step-by-Step Setup (Recreate the Reference Proton Setup)

### 1. Prerequisites
- **Hardware**: AMD Radeon GPU (RDNA 2/3/4 recommended — `xmem` uses patched Mesa RADV and will **not** work on NVIDIA) with **Resizable BAR (ReBAR / Above 4G Decoding)** enabled in BIOS, ≥16 GB VRAM / 32 GB RAM recommended.
- **Proton (strongly recommended over stock system Wine)**:
  - Install **Proton-CachyOS** (`proton-cachyos-slr` on CachyOS/Arch), **GE-Proton** (`~/.local/share/Steam/compatibilitytools.d/GE-Proton*`), or Steam **Proton - Experimental**.
  - `env.sh` **automatically detects Proton** in that order (`proton-cachyos-slr` → `GE-Proton*` → `Proton - Experimental` → `Proton*`). You can also set `PROTON=/path/to/proton` in `run.conf`.
  - *(Stock system Wine is supported as a fallback via `USE_SYSTEM_WINE=1`, but Proton is strongly recommended for FSYNC/NTSYNC performance and avoiding Wine 11.23 patch issues.)*
- **Build tools** (checked automatically by `setup.sh`):
  `git`, `curl`, `unzip`, `tar`, `xz`, `python3`, `ninja`, `glslangValidator`, `clang-cl`, `lld-link`, `llvm-lib`, `x86_64-w64-mingw32-gcc`, `x86_64-w64-mingw32-strip`, `widl`, `cargo`, `rustup`, `make`, `flex`, `bison`, `systemd-run`, `unshare`.

  Example on Arch / CachyOS:
  ```sh
  sudo pacman -S --needed git curl unzip tar xz python ninja glslang clang lld llvm \
    mingw-w64-gcc mingw-w64-tools rustup make flex bison util-linux
  ```
  *(Make sure Rust has the Windows MSVC target: `rustup target add x86_64-pc-windows-msvc`.)*

### 2. Clone & Build (`release` binary + isolated Mesa RADV + vkd3d-proton + Proton prefix)
```sh
git clone <your-repo-url> coastingVI-xmem
cd coastingVI-xmem
./setup.sh
```
What `setup.sh` builds locally (never touches system Mesa, system Wine, or Steam):
1. `sdk` — Windows MSVC/SDK headers (`deps/msvc` via `xwin`) for cross-compiling `victory.exe` on Linux.
2. `dlls` — `dxcompiler.dll`, `dxil.dll`, DXVK `dxgi.dll`, `d3dcompiler_47.dll`.
3. `mesa` — Isolated Mesa `26.3.1` RADV with `patches/mesa.patch` (`deps/mesa-inst/`).
4. `vkd3d` — `vkd3d-proton` with `patches/vkd3d.patch`.
5. `wine` — Automatically skipped when using **Proton** (or if system Wine `11.23+` already refactored mapped views).
6. `prefix` — Isolated Proton/Wine prefix under `local/prefix` with the built `d3d12.dll` / `d3d12core.dll` / `dxgi.dll`.
7. `victory` — Optimized **`release`** binary (`-C target-cpu=x86-64-v3`) at `target/x86_64-pc-windows-msvc/release/victory.exe`. *(Pass `PROFILE=diag ./build.sh` if you ever want a diagnostics build.)*

### 3. Configure `run.conf`
Create `run.conf` in the repo root pointing to your dump directory (containing `game_scarlett_master.exe` and `shaders.rpf`):
```sh
cat > run.conf <<'EOF'
GAME=/path/to/your/dump
# Optional: pin a specific Proton install (otherwise auto-detected)
# PROTON=/usr/share/steam/compatibilitytools.d/proton-cachyos-slr
# Recommended shader fixes (NaN guard + Early Depth):
VICTORY_NAN_GUARD=1
VICTORY_EARLY_DEPTH=1
# Optional: cap to ~30 FPS for steadier frametimes:
# VICTORY_FRAME_INTERVAL_MS=33
EOF
```
Saves, caches, and logs all stay under `local/`.

### 4. Pre-translate Shaders & Play
**Always pre-translate shaders first** (avoids heavy live shader compilation stutter):
```sh
./run.sh shaders
./run.sh play
```
After your first gameplay session, warm the recorded host pipelines once to cut compile hitching on future launches:
```sh
./run.sh warm
```

**Optional — AMD FSR 4 upscaling:**
```sh
./setup.sh fsr4
./run.sh play VICTORY_FSR_4K=performance   # or balanced / quality
```

**Experimental — AMD FidelityFX frame generation:** after setting up FSR 4,
install the frame-generation provider and enable it alongside the upscaler:
```sh
./setup.sh fsrfg
./run.sh play VICTORY_FSR_4K=performance VICTORY_FIDELITYFX_FRAMEGEN=1
```
Mode `1` uses the analytical 3.x provider. Mode `4` requests the experimental
ML provider and needs a compatible GPU, driver and matching in-game camera
data. Check the log for the selected provider and generated frames. If the
provider cannot initialize or frame inputs are unavailable, ordinary frames
are presented instead. Do not enable LSFG-VK at the same time.

The F3 panel shows native FPS separately from FG's proxy-reported presentation
rate; `FG ON -- FPS` means the presentation-rate sample is not ready. The
Series X path captures the scene before the recognized game HUD composition
to reduce UI ghosting. A user confirmed that this resolved their HUD issue;
results may vary with the game build and scene.

---

## Troubleshooting (Setup & Low FPS)

- **Low FPS (10–20 FPS instead of 35–45 FPS)**:
  1. Make sure you are running the **`release`** binary (`target/.../release/victory.exe`), NOT `diag`. Check the `Runtime: ... | Binary: ...` line printed by `./run.sh play`.
  2. Make sure **Proton** is being used (check `Runtime:` output; if it says `/usr/bin/wine`, install Proton-CachyOS / GE-Proton or set `PROTON=/path/to/proton` in `run.conf`).
  3. Confirm **Resizable BAR (ReBAR / Above 4G Decoding)** is enabled in BIOS.
  4. Make sure you ran `./run.sh shaders` (and `./run.sh warm` after your first run) with the same `VICTORY_NAN_GUARD` / `VICTORY_EARLY_DEPTH` settings you play with.
  5. Confirm `WINEFSYNC=1` and `RADV_LAZY_L2_WRITEBACK=1` are active (both are now enabled by default in `env.sh` / `run.sh`).
- **`patches/wine.patch` failed on Wine 11.23+**:
  - Updated `setup.sh` automatically skips `wine.patch` when using Proton or when a newer Wine (`11.23+`) fails to apply it. Pull the latest commit and re-run `./setup.sh`.
- **Want lighter settings / lower VRAM**:
  - Add `CONSOLE=series-s` to `run.conf` (runs the Xbox Series S profile instead of Series X).

---

## Controls & Runtime Overrides

### Shortcuts
- **`F3`**: Show / hide the built-in `coastingVI | xmem` HUD
- **`Shift+F3`**: Toggle full / compact HUD bar
- **`Shift+1` / `Shift+2` / `Shift+3` / `Shift+4`**: Select HUD size (100%, 150%, 200%, 250%; limited by the window)
- **`Esc`**: Pause menu
- **`F2` / `F6` / `` ` ``**: Unlock mouse cursor
- Customize bindings in `config/native-keys.default.txt`.

### Common Runtime Overrides (`run.conf` or `./run.sh play KEY=VAL`)

| Setting | Default | Effect |
|---------|---------|--------|
| `PROTON` | auto-detected | Path to Proton folder (must contain `files/bin/wine`) |
| `USE_SYSTEM_WINE` | `0` | `1` forces system `wine` instead of Proton |
| `VICTORY_OUTPUT` | `2560x1440` | Render / UI output resolution |
| `VICTORY_FRAME_INTERVAL_MS` | `0` | Frame pacing cap in ms (`33` ≈ 30 FPS; `0` = uncapped) |
| `VICTORY_NAN_GUARD` | `0` | `1` clamps NaN/±Inf pixel colour exports (re-run `./run.sh shaders`) |
| `VICTORY_EARLY_DEPTH` | `0` | `1` enables `ForceEarlyDepthStencil` on eligible pixel shaders |
| `VICTORY_UNIFIED_VRAM_MB` | `1024` | Max MiB of unified memory placed in ReBAR VRAM (`0` = unlimited) |
| `VICTORY_TEXTURE_ROOM_PERCENT` | `86` | Texture admission ceiling (% of DXGI VRAM budget) |
| `VICTORY_AMBIENT_MOST` | `2.2` | Max multiplier for RT-off diffuse probe leftover light (`4.0` = upstream) |
| `CONSOLE` | `series-x` | `series-s` for lighter Series S profile |
| `VICTORY_FSR_4K` | unset | `performance` / `balanced` / `quality` (requires `./setup.sh fsr4`) |
| `VICTORY_FIDELITYFX_FRAMEGEN` | unset | `1`: analytical frame generation; `4`: experimental ML (requires FSR upscaling and `./setup.sh fsrfg`) |
| `LSFGVK` | `0` | `1` allows the separately installed and configured LSFG-VK layer; does not enable native FSR Frame Generation |
| `VICTORY_RECORDS` | `1` | `0` fixes main-character face skin artifact (slightly slower) |
| `VICTORY_BVH_BUILDER` | `0` | `1` enables experimental Ray Tracing |
| `VICTORY_PANEL` | `1` | `compact` or `0` to change initial HUD state |
| `SAFE` | `0` | `1` enables conservative fallback switches |
| `MUTE` | `0` | `1` disables audio |

---

## Highlights vs Upstream `VIctory-xmem`

- **Proton-First Launcher & Optimized Release Build**: Auto-detects Proton (`proton-cachyos-slr` / `GE-Proton` / `Proton - Experimental`), builds `release` with `-C target-cpu=x86-64-v3`, enables `WINEFSYNC=1` + `RADV_LAZY_L2_WRITEBACK=1`, and gracefully handles Wine `11.23+`.
- **VRAM Budget & Streaming Fixes**: Caps ReBAR unified-memory reservation (`VICTORY_UNIFIED_VRAM_MB=1024`), always reclaims empty 64 MiB texture/staging pool heaps asynchronously via `host::retire()`, drives eviction from real DXGI VRAM (`80/86/92%` → `76/78/80%` below the `86%` admission line), releases unused RT reserve after 20 s, and logs live `pool / staging / vram / shared MB`.
- **RADV GPUVM Fault Fix (`0x887A0005`) & Boot Fixes**: Async `host::retire()` on pool and tile heaps (`REST=5000 ms`, `bury_lag=128`), black boot window (`GCLP_HBRBACKGROUND` + `WM_ERASEBKGND`), 8 MiB pipeline compiler stacks, and `warm-bad.txt` hung-shader skipping.
- **Lighting, Reflections & Opt-In Shader Guards (RT OFF)**: `Role::Reflected`, `Role::ReflectedAlpha`, `VICTORY_AMBIENT_REFLECT_IN`, `VICTORY_AMBIENT_BLUE_FILTER=1`, `VICTORY_AMBIENT_MOST=2.2`, plus opt-in `VICTORY_NAN_GUARD=1` (Neptune `25fbf69`) & `VICTORY_EARLY_DEPTH=1` (myokex `c3723f3`).
- **Recent PRBC fixes (merged on `sex`)**: Texture-pool allocation now cuts space from partial blocks before empty ones and chooses the fullest fitting tile heap (`40b762d`, `27d42f5`); texture read-back/reuse and stale small-texture cases were addressed (`bbaf71d`, `1a29323`, `77feab2`); frame pacing and pipeline-worker recovery were updated (`1580307`, `bd2d8b8`). Treat these as mitigations, not proof that the related VRAM, streaming, or frametime issues are resolved; validate with the same workloads listed below.


---

## Current Known Issues

- **High VRAM over long sessions (64 MiB texture pool fragmentation)**: After 5+ minutes of driving, fragmented free holes inside 64 MiB texture pool heaps can hold 2–4+ GiB of committed VRAM and trigger aggressive eviction.
- **Texture streaming pop-in & ground flickering**: High-speed driving and rapid camera movement can still show texture pop-in and occasional ground texture flickering while mip levels stream/evict.
- **Short-range / player-following shadows (RT OFF)**: With ray tracing disabled (`VICTORY_BVH_BUILDER=0`), shadows render within a limited radius around the player and pop in as you move.
- **Frame generation shadow ghosting**: Moving traffic shadows can leave trails with FG on, even when FSR upscaling alone is clean. Camera near/far handling was updated, but its effect on this issue has not yet been verified in gameplay.
- **Building reflections & lighting flicker (RT OFF)**: Some building windows, glossy surfaces, and indirect lights still flash colors without RT. `VICTORY_NAN_GUARD=1 VICTORY_EARLY_DEPTH=1` helps, but does not eliminate all reflection flicker.
- **Frametime dips while driving fast**: Dense city intersections and fast vehicle traversal can still dip below 30 FPS due to draw-count spikes and CPU command-list/streaming load (`VICTORY_FRAME_INTERVAL_MS=33` smooths pacing).
- **`VICTORY_LEVELS_ON_DEMAND=1` crashes on RADV + xmem**: Overflows `radv/amdgpu` command-submission memory (`Not enough memory for command submission.` / `0x887A0005`) during loading. Keep `VICTORY_LEVELS_ON_DEMAND=0`.
- **Main-character face skin artifact with `VICTORY_RECORDS=1`**: Set `VICTORY_RECORDS=0` as a workaround (slight FPS cost).
- **Potential shader conversion overflow**: `v_cvt_flr_i32_f32` and `v_cvt_rpi_i32_f32` cast rounded floats before handling infinities or finite values outside the signed 32-bit range. The later saturation logic handles NaNs only; out-of-range results may be incorrect (`crates/victory-shader/src/emit/lower.rs`, introduced in `2957041`; tracked in [issue #12](https://github.com/oguska/coasting/issues/12)). Not reproduced on hardware.

### Fix and validation order

Run the diagnostic captures (Popwatch, visual replay, levels trace) with the
options in [diagnostic.md](diagnostic.md).

1. **[VRAM fragmentation](https://github.com/oguska/coasting/issues/1):** PRBC fixes now prefer cutting partial blocks and reserving tiles from the fullest fitting heap (`40b762d`, `27d42f5`); not yet validated on a comparable five-minute drive. The free-byte counter excludes pieces still in their five-second reuse delay; it is not a measure of the largest contiguous hole. Compare pool MiB, peak VRAM and evictions.
2. **[Streaming](https://github.com/oguska/coasting/issues/2) and [driving dips](https://github.com/oguska/coasting/issues/5):** PRBC fixes cover reused/stale texture readbacks and small UAV texture copies (`1a29323`, `bbaf71d`, `77feab2`); verify whether pop-in/flicker improves. Release builds no longer collect the indirect-argument address histogram on every draw; use `diag` for that breakdown. Compare individual frame times, not percentiles of interval-average FPS.
3. **[On-demand levels](https://github.com/oguska/coasting/issues/6):** Keep disabled by default. For an explicit loading trial, `VICTORY_LEVELS_BATCH_MB=64` caps new title-upload mappings across unfinished submissions; it does not cap all RADV memory. `VICTORY_LEVELS_TRACE=1` records payload size, mapping calls and submission depth. Compare using the same save before reconsidering the default.
4. **[Face skin](https://github.com/oguska/coasting/issues/7):** Canonical descriptor holds now survive a concurrent reclaim and are released on heap teardown (based on [upstream PR #1](https://codeberg.org/erry/coasting/pulls/1)). Keep the records-off workaround until matched close-ups confirm the visual result.
5. **[RT-off shadows](https://github.com/oguska/coasting/issues/3) and [reflections](https://github.com/oguska/coasting/issues/4):** Capture the same view on both sides of the shadow cutoff; the alternate cascade biases affect cache warming, not draw distance. For flicker, compare consecutive frames. The named reflection clamp now skips ambiguous UAV bindings instead of writing the first matching image.
6. **[Experimental RT](https://github.com/oguska/coasting/issues/8):** `victory.exe warm --probe <key>` retries one locally quarantined pipeline in a supervised worker without editing `warm-bad.txt`. A successful compile is not a rendering test. Keep RT off by default.

Windows unit tests need Proton’s vkd3d DLL directory first:
`source env.sh && export WINEPATH=$(win "$PROTON_DIR/files/lib/vkd3d/x86_64-windows")`.
Without it, Wine can exit status 53 before the test harness starts.

---

## Patches

- `patches/mesa.patch` — Mesa 26.3.1 RADV unified-memory alias mapping + mirror arena + lazy L2 writeback
- `patches/vkd3d.patch` — `vkd3d-proton` large descriptor heap enablement
- `patches/wine.patch` — Wine server RB-tree mapped-view lookup (Wine bug 60868, for older system Wine builds)

---

## Credits

Built directly on **[VIctory-xmem](https://github.com/lobomfz/VIctory-xmem)** by **lobomfz**, and **[VIctory](https://github.com/Marvisak/VIctory)** by **Marvisak** and contributors:
- [lobomfz/VIctory-xmem](https://github.com/lobomfz/VIctory-xmem) (unified-memory RADV architecture)
- [Marvisak/VIctory](https://github.com/Marvisak/VIctory) (core translator & HLE runtime)
- [proneonn/Vertex](https://github.com/proneonn/Vertex) (Native KB+M, pool reclamation & VRAM tuning ideas)
- [hotdaduska/hotscarlett](https://git.ctag-cf.com/hotdaduska/hotscarlett) (`VICTORY_NAN_GUARD`, `VICTORY_EARLY_DEPTH`, DirectStorage worker tuning)
- [LibsMQG/hle-d3d12-amd](https://github.com/LibsMQG/hle-d3d12-amd) by **libs** (placed-view shapes keyed without a texture description's filler and the view words the host never reads: the placed-view shape leak), and the fixes it carries: **EatCodeSleep2** (stale descriptors on null CBV writes), **AscilCH** (`v_div_fixup_f32` infinities, fence COM references held in queue waits/signals), **David** (PSV0 semantic names, repeats included), **HailLucifer666** (exact placement page give-back), **avt0m4t** (gamepad state for non-gamepad readings); ported to coasting by **PRBC**
- [PRBC/coasting — `pr` branch](https://codeberg.org/PRBC/coasting/src/branch/pr) (texture-pool allocation, texture read-back and reuse, frame pacing, and pipeline-worker fixes)
- [crossducking/RAZDA4A-XEN](https://github.com/crossducking/RAZDA4A-XEN) (FidelityFX frame-generation integration and proxy swapchain)
- [trustno1-coder/VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA) (pre-HUD scene capture for frame generation and camera near/far handling)
- [Belobug](https://github.com/Belobug/VIctory-Belobug-AMD), [myokex](https://github.com/myokex/victory-amd), [PastiiJay/klbf-lab](https://github.com/PastiiJay/klbf-lab), [avatarmanz](https://github.com/avatarmanz/VIctory-7900XTX), [fxceless](https://github.com/fxceless/victory-fork), [DexNom](https://github.com/DexNom/VIctory), [FQY55kai](https://github.com/FQY55kai/ZJOU-VICTORY), [triippywhale](https://github.com/triippywhale/VIctory-7900XTX), Neptune, SmokinDoinkV1, Geckomacabre, and cxy0072019-sketch.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
