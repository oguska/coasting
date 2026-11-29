# Diagnostic runs

Popwatch and visual replay require a **diagnostics** build. Build it with
`PROFILE=diag ./build.sh`, then select it explicitly with
`EXE="$PWD/target/x86_64-pc-windows-msvc/diag/victory.exe"` when launching.
Pass runtime options as trailing `VAR=value` arguments or as quoted
`KEY=value` lines in `run.conf` (that file is sourced by Bash).

```bash
./run.sh play VAR=value VAR=value ...
```

Paths that the game writes (capture folders, popwatch pictures) must be
**Windows-visible**: the process runs under Wine, so use a `Z:\...` path
(`Z:` maps the Linux filesystem). Create the folder first.

When the launcher creates a log, it writes to `local/run/play-<timestamp>.log`
and links `local/run/last.log`. Otherwise, output goes to the terminal.

## Popwatch — textures that pop

Reads back every presented frame inside a time window, shrinks it, and diffs it
block-by-block against its neighbours.

| Variable | Value | Meaning |
|----------|-------|---------|
| `VICTORY_POP_WATCH` | `10-20,30-40` | Watch frames during these **seconds-since-start** ranges. Comma-separated `<from>-<to>`. |
| `VICTORY_POP_FOLDER` | `Z:\...\pop` | Save pictures around detected blips, lone blocks or steps (640 px wide, at most 200 sets). |
| `VICTORY_POP_ALL` | `1` | Save each captured frame, including frames without a detected event. |

```bash
PROFILE=diag ./build.sh
mkdir -p local/pop
./run.sh play "EXE=$PWD/target/x86_64-pc-windows-msvc/diag/victory.exe" \
  VICTORY_POP_WATCH=120-150 VICTORY_POP_ALL=1 \
  'VICTORY_POP_FOLDER=Z:\home\oguska\Projects\Code\coasting\local\pop'
```

Choose the time window to cover gameplay: times are measured from process start,
not from loading a save. Without `VICTORY_POP_ALL=1`, no pictures are saved if
no qualifying event is detected. Readbacks and saving affect performance.

Logged in the run log, per range:

- **blips** — a block shown differently on one frame while the frames before
  and after agree (a texture went black/grey/other for one frame).
- **steps** — a block that changes from one frame to the next and stays, while
  most of the picture is still.
- **lone blocks** — a block in neither neighbour (camera-moved blip).

Flagged frames also report the **streaming-counter deltas** over the same two
presents — evictions, remakes, partial uploads, upload bytes — which is the
evidence for the streaming issue (#2).

## Visual replay capture

Record one or a few frames, then replay them offline for a matched image
comparison. Used for the no-code-change visual issues (#3 shadow cutoff,
#4 reflection flicker, #7 face skin).

Capture at runtime:

| Variable | Value | Meaning |
|----------|-------|---------|
| `VICTORY_RECORD` | `Z:\...\cap` | Turn on recording into this folder. |
| `VICTORY_RECORD_AT` | `f1200` or `12.5` | Capture at frame `f<n>`, or at seconds. |
| `VICTORY_RECORD_FRAMES` | `1` | How many frames to record. |
| `VICTORY_RECORD_ALWAYS` | `1` | Record continuously. |

Replay offline using the diagnostics binary under Wine:

```bash
source env.sh
"$WINE_BIN" target/x86_64-pc-windows-msvc/diag/victory.exe replay <capture> \
    --loops 1 --timing detailed --image <out.png>
```

## Streaming / on-demand levels

| Variable | Value | Meaning |
|----------|-------|---------|
| `VICTORY_LEVELS_BATCH_MB` | `64` | Cap newly mapped upload tiles across unfinished submissions. Does not cap all RADV memory. |
| `VICTORY_LEVELS_TRACE` | `1` | Log staged upload bytes, sparse mapping calls and submission depth. |

## Diagnostics profile (investigative only)

The per-draw indirect-address histogram — the "which draws are hot" breakdown —
is compiled only in the `diag` profile. Build with `PROFILE=diag ./build.sh`.
Use it to understand a hot path, **not** to measure the driving-dip fix (#5):
that cost is what the release fix removes, so timing #5 must run on release.
