//! Frame pacing: the title sets a frame interval and waits for each frame
//! to begin. Ours is a clock started by the first interval set, ticking
//! once per interval; the token is the frame number. Each event kind
//! (origin, vblank, flip) happens once per tick, so two waits for the same
//! kind never end on the same tick: the title polls the origin
//! with "token on time-out" (starting its next frame at once) and is paced
//! by a blocking wait for the flip before each present.
//!
//! shortcut: event offsets are ignored (every event is at the tick); tie
//! the clock to presentation if a title paces by them.
//!
//! `VICTORY_FRAME_INTERVAL_MS=<ms>` ticks at that interval whatever the
//! title sets (16.667: 60 a second; 0: no wait at all, every wait ends at
//! once); unset, the title's interval as before. The loader gives the title
//! the matching frame rate too (`victory_loader::frame_rate`), as the title
//! would otherwise keep to its 30 with a limiter of its own.
//!
//! `VICTORY_FPS=N` (off by default; from libs/main): light frames, those
//! after 8 frames in a row of at most `VICTORY_FPS_DRAWS` draws each (500;
//! `all`: every frame), such as the title's videos, loading screens, pause
//! menu and map, are only held to at least 1/N s each, with no rounding to
//! the ticks (a frame of 20 ms shows at 50 a second, not 30);
//! `VICTORY_FPS=0` does not hold them. The first frame with more draws is
//! back on the ticks, and the world's frames stay there. The title's own
//! limiter is let through in light frames (`victory_hle`'s `fpslimit`), and
//! its simulation's shortest step follows N (`victory_loader`'s
//! `frame_rate`), so game time keeps to the wall clock.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use crate::clock::Instant;

use crate::object::{HRESULT, S_FALSE, S_OK, This};

/// What a wait returns when its time is up first.
const TIMEOUT: HRESULT = S_FALSE;
/// The frame-origin event: the one that starts frames and makes tokens.
const ORIGIN: u32 = 0;
/// Make the frame's token even if the wait times out (the title starts the
/// frame early).
const TOKEN_ON_TIMEOUT: u32 = 2;
const SIXTIETH: Duration = Duration::from_micros(16_667);

/// `VICTORY_FRAME_INTERVAL_MS`: the interval asked for in place of the
/// title's (zero: no wait). Read once.
fn asked() -> Option<Duration> {
    static ASKED: std::sync::OnceLock<Option<Duration>> = std::sync::OnceLock::new();
    *ASKED.get_or_init(|| {
        let spec = std::env::var("VICTORY_FRAME_INTERVAL_MS").ok()?;
        let ms = parse_ms(&spec);
        match ms {
            Some(d) => tracing::info!(interval = ?d, "frame interval of ours in place of the title's (VICTORY_FRAME_INTERVAL_MS)"),
            None => tracing::warn!(spec, "VICTORY_FRAME_INTERVAL_MS: expected milliseconds from 0 to 1000; the title's interval kept"),
        }
        ms
    })
}

/// `16.667` → 16,667 us; 0 → zero; negative, more than a second or not a
/// number → `None`.
fn parse_ms(spec: &str) -> Option<Duration> {
    let ms = spec
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|ms| ms.is_finite() && (0.0..=1000.0).contains(ms))?;
    Some(Duration::from_nanos((ms * 1e6).round() as u64))
}

#[cfg(all(windows, feature = "diagnostics"))]
static WORLD: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

#[cfg(all(windows, feature = "diagnostics"))]
pub fn scripted_world() -> Option<std::time::Duration> {
    WORLD.get().map(std::time::Instant::elapsed)
}

#[cfg(all(windows, feature = "diagnostics"))]
pub(crate) fn scripted_present() {
    static RANGE: std::sync::LazyLock<Option<(u64,u64)>> = std::sync::LazyLock::new(|| {
        std::env::var_os("VICTORY_KEYS_WORLD")?;
        let raw = std::env::var("VICTORY_KEYS_WORLD_DRAWS").ok()?;
        let (lo,hi) = raw.split_once(':')?;
        let limits = (lo.parse().ok()?, hi.parse().ok()?);
        (limits.0 <= limits.1).then_some(limits)
    });
    static LAST: AtomicU64 = AtomicU64::new(0);
    static FRAMES: AtomicU64 = AtomicU64::new(0);
    static MATCHES: AtomicU64 = AtomicU64::new(0);
    let Some((min,max)) = *RANGE else { return };
    if WORLD.get().is_none() && FRAMES.fetch_add(1, Ordering::Relaxed) % 16 == 0 {
        let draws = crate::draw::drawn();
        let prior = LAST.swap(draws, Ordering::Relaxed);
        let mean = draws.saturating_sub(prior) / 16;
        if prior != 0 && (min..=max).contains(&mean) {
            if MATCHES.fetch_add(1, Ordering::Relaxed) == 1 {
                WORLD.get_or_init(|| { tracing::info!(mean, "scripted world ready"); std::time::Instant::now() });
            }
        } else {
            MATCHES.store(0, Ordering::Relaxed);
        }
    }
}

struct Clock {
    start: Instant,
    interval: Duration,
    /// The tick number at `start` (ticks go on across interval changes).
    first: u64,
}

static CLOCK: Mutex<Option<Clock>> = Mutex::new(None);
static FRAME: AtomicU64 = AtomicU64::new(0);

fn clock() -> std::sync::MutexGuard<'static, Option<Clock>> {
    CLOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// `VICTORY_FPS`: our pacing of light frames in place of the title's.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Rate {
    /// Unset: the title's interval for every frame.
    Title,
    /// Frames after one of at most `draws` draws are held to at least
    /// `least` each (zero: not held); the others keep the title's interval.
    Light { least: Duration, draws: u32 },
}

/// Light frames: those after a frame of at most this many draws (the
/// title's videos and loading screens drew 3 to 19 a frame, its pause menu
/// 68 to 83, its map 245 to 290; its world 6,000 and more, the settings
/// menu over it too).
const LIGHT_DRAWS: u32 = 500;

fn rate_from(fps: Option<&str>, draws: Option<&str>) -> Rate {
    let least = match fps.map(str::trim).map(str::parse::<u32>) {
        Some(Ok(0)) => Duration::ZERO,
        Some(Ok(n)) => Duration::from_nanos(1_000_000_000 / u64::from(n)),
        _ => return Rate::Title,
    };
    let draws = match draws.map(str::trim) {
        Some("all") => u32::MAX,
        Some(d) => d.parse().unwrap_or(LIGHT_DRAWS),
        None => LIGHT_DRAWS,
    };
    Rate::Light { least, draws }
}

fn rate() -> Rate {
    static RATE: OnceLock<Rate> = OnceLock::new();
    *RATE.get_or_init(|| {
        let var = |name: &str| std::env::var(name).ok();
        let rate = rate_from(
            var("VICTORY_FPS").as_deref(),
            var("VICTORY_FPS_DRAWS").as_deref(),
        );
        if rate != Rate::Title {
            tracing::warn!(
                ?rate,
                "VICTORY_FPS: light frames are not paced by the title's interval"
            );
        }
        rate
    })
}

/// Light frames in a row before ours begin: one frame of few draws amid
/// the world's (a cut to black) keeps the title's ticks. The first frame
/// with more draws ends them.
const LIGHT_AFTER: u32 = 8;

/// Light frames in a row so far.
static LIGHT_RUN: AtomicU32 = AtomicU32::new(0);

fn next_run(run: u32, draws: u32, most: u32) -> u32 {
    if draws <= most {
        run.saturating_add(1)
    } else {
        0
    }
}

/// A frame began; the one before drew `draws`.
fn count_light(draws: u32) {
    if let Rate::Light { draws: most, .. } = rate() {
        let run = next_run(LIGHT_RUN.load(Ordering::Relaxed), draws, most);
        LIGHT_RUN.store(run, Ordering::Relaxed);
    }
}

/// For a light frame (the last `LIGHT_AFTER` frames drew at most the
/// switch's draws each), the least time its waits hold it to; `None`: the
/// title's ticks.
fn light() -> Option<Duration> {
    match rate() {
        Rate::Title => None,
        Rate::Light { least, .. } => {
            (LIGHT_RUN.load(Ordering::Relaxed) >= LIGHT_AFTER).then_some(least)
        }
    }
}

/// Whether `VICTORY_FPS` asks for our pacing of light frames (the title's
/// own frame limiter is then let through in them: `victory_hle`'s
/// `fpslimit`).
pub fn fps_asked() -> bool {
    rate() != Rate::Title
}

/// Whether light frames run now (`VICTORY_FPS`, the last `LIGHT_AFTER`
/// frames light).
pub fn light_frames() -> bool {
    light().is_some()
}

/// `VICTORY_FPS`'s rate: at most this many light frames a second (0: no
/// limit); `None` when unset.
pub fn light_fps() -> Option<u32> {
    match rate() {
        Rate::Title => None,
        Rate::Light { least, .. } => Some(fps_of(least)),
    }
}

/// Frames a second of a least frame time (0 for none).
fn fps_of(least: Duration) -> u32 {
    if least.is_zero() {
        0
    } else {
        (1e9 / least.as_nanos() as f64).round() as u32
    }
}

/// Whether the last frame wait was a light frame's.
static WAS_LIGHT: AtomicBool = AtomicBool::new(false);
/// Changes between light frames and the title's ticks.
static SWITCHES: AtomicU64 = AtomicU64::new(0);

/// Light frames begin or end (logged, the first 200 times). Light waits take
/// no ticks, so back on the title's the first wait ends at once on the tick
/// that passed, as after any long frame.
fn switched(light: bool) {
    if SWITCHES.fetch_add(1, Ordering::Relaxed) < 200 {
        let draws = PRESENTED_DRAWS.load(Ordering::Relaxed);
        let to = if light {
            "light frames, ours"
        } else {
            "the title's interval"
        };
        tracing::info!(draws, frame = current(), "VICTORY_FPS: {to}");
    }
}

/// Per event kind: when the last light wait for it ended (nanoseconds from
/// the first one; 0: none yet).
static LIGHT_END: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

fn light_now() -> u64 {
    static BASE: OnceLock<Instant> = OnceLock::new();
    (BASE.get_or_init(Instant::now).elapsed().as_nanos() as u64).max(1)
}

/// A light frame's wait: it ends `least` after the last one for `kind`
/// ended (at once if that has passed), or at the time-out first. Two waits
/// for one kind do not end on one turn: a loser waits its `least` again.
fn light_wait(kind: u32, least: Duration, limit: Duration, slept: &mut Duration) -> HRESULT {
    let end = &LIGHT_END[(kind as usize).min(LIGHT_END.len() - 1)];
    let least = least.as_nanos() as u64;
    loop {
        let before = end.load(Ordering::Relaxed);
        let now = light_now();
        let due = if before == 0 { now } else { before + least };
        let wait = Duration::from_nanos(due.saturating_sub(now));
        let left = limit.saturating_sub(*slept);
        if wait > left {
            std::thread::sleep(left);
            *slept += left;
            return TIMEOUT;
        }
        if !wait.is_zero() {
            std::thread::sleep(wait);
            *slept += wait;
        }
        if end
            .compare_exchange(before, light_now(), Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
        {
            return S_OK;
        }
    }
}

/// Device method: a frame every `length` microseconds. The period is how
/// many intervals a frame may take to reach the display (pipeline depth),
/// not part of the rate.
pub(crate) extern "system" fn set_interval(
    _: This,
    _output: This,
    length: u32,
    _period: u32,
    _flags: u32,
) -> HRESULT {
    let asked_by_title = match length {
        0 => SIXTIETH,
        us => Duration::from_micros(u64::from(us)),
    };
    let interval = asked().unwrap_or(asked_by_title);
    tracing::info!(?interval, title = ?asked_by_title, "frame interval");
    // A new interval starts from now, after the last tick handed out.
    let first = LAST
        .iter()
        .map(|t| t.load(Ordering::Relaxed))
        .max()
        .unwrap_or(0);
    *clock() = Some(Clock {
        start: Instant::now(),
        interval,
        first,
    });
    S_OK
}

/// Device method: events are scheduled at every tick.
pub(crate) extern "system" fn schedule(
    _: This,
    _kind: u32,
    _offset: u32,
    _list: *const u8,
    _flags: u32,
) -> HRESULT {
    S_OK
}

/// Frames begun so far (frame waits that ended).
pub(crate) fn current() -> u64 {
    FRAME.load(Ordering::Relaxed)
}

/// For tests of what is done once a frame.
#[cfg(test)]
pub(crate) fn test_advance() {
    FRAME.fetch_add(1, Ordering::Relaxed);
}

/// Per event kind (origin, vblank, flip and later kinds): the last tick a
/// wait for it ended on.
static LAST: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

fn last(kind: u32) -> &'static AtomicU64 {
    &LAST[(kind as usize).min(LAST.len() - 1)]
}

/// The next tick after now and after the last one a wait for `kind` ended
/// on (an event happens once per tick: a wait woken a little early must not
/// let the next one end on the same tick), and how long until it.
fn next_tick(kind: u32) -> (u64, Duration) {
    let mut clock = clock();
    let c = clock.get_or_insert_with(|| Clock {
        start: Instant::now(),
        interval: asked().unwrap_or(SIXTIETH),
        first: 0,
    });
    if c.interval.is_zero() {
        // No wait: every wait ends at once, on a tick of its own.
        let tick = last(kind).load(Ordering::Relaxed) + 1;
        return (tick, Duration::ZERO);
    }
    let elapsed = c.start.elapsed().as_nanos();
    let interval = c.interval.as_nanos().max(1);
    let tick =
        (c.first + (elapsed / interval + 1) as u64).max(last(kind).load(Ordering::Relaxed) + 1);
    let at = u128::from(tick - c.first) * interval;
    (
        tick,
        Duration::from_nanos(at.saturating_sub(elapsed) as u64),
    )
}

/// Device method: blocks until the next tick (or the time-out); an origin
/// wait then hands out the new frame's token. Other events keep the token
/// the title passes. Ticks are absolute (start plus whole intervals), so
/// lateness never accumulates.
pub(crate) extern "system" fn wait(
    _: This,
    kind: u32,
    timeout_ms: u32,
    _list: *const u8,
    flags: u32,
    token: *mut u64,
) -> HRESULT {
    let origin = kind == ORIGIN;
    let (mut tick, mut wait) = next_tick(kind);
    let limit = Duration::from_millis(u64::from(timeout_ms));
    // A blocking wait for an event that has happened since the last wait
    // for it ended (a frame took longer than a tick) ends at once, on the
    // tick that passed: sleeping on to the next one cost 17 ms of every
    // 730 ms frame (run 58: "2.0 frame waits sleeping 16.8 ms"). Polls (a
    // time-out shorter than a tick) answer as before.
    // `VICTORY_LATE_WAITS=1` sleeps to the next tick, as before.
    static SLEEP: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*SLEEP.get_or_init(|| std::env::var_os("VICTORY_LATE_WAITS").is_some_and(|v| v == "1"))
        && limit >= wait
        && tick > last(kind).load(Ordering::Relaxed) + 1
    {
        tick -= 1;
        wait = Duration::ZERO;
    }
    let _called = crate::timeline::span("the title's frame wait");
    let light = light();
    if WAS_LIGHT.swap(light.is_some(), Ordering::Relaxed) != light.is_some() {
        switched(light.is_some());
    }
    // `VICTORY_FRAME_WAIT_CLAIM=1`: the tick is this waiter's only when it
    // advanced `last`, so two waits that wake together do not both end on
    // it; a loser waits again on the next tick, until its deadline
    // (measured from the call, so a sleep that woke late does not stretch
    // it). Off: every waiter of a tick ends on it, as before.
    static CLAIM: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let claim = *CLAIM
        .get_or_init(|| std::env::var_os("VICTORY_FRAME_WAIT_CLAIM").is_some_and(|v| v == "1"));
    let mut slept = Duration::ZERO;
    let hr = if let Some(least) = light {
        light_wait(kind, least, limit, &mut slept)
    } else {
        loop {
            if wait > limit.saturating_sub(slept) {
                std::thread::sleep(limit.saturating_sub(slept));
                break TIMEOUT;
            }
            if !wait.is_zero() {
                std::thread::sleep(wait);
            }
            slept += wait;
            if last(kind).fetch_max(tick, Ordering::Relaxed) < tick || !claim {
                break S_OK;
            }
            (tick, wait) = next_tick(kind);
        }
    };
    #[cfg(all(windows, feature = "diagnostics"))]
    {
        use crate::copystat::{C, add};
        add(C::PaceWaits, 1);
        add(C::PaceUs, wait.min(limit).as_micros() as u64);
    }
    // A frame begun on a time-out takes no tick: its flip still does.
    if origin && (hr == S_OK || flags & TOKEN_ON_TIMEOUT != 0) {
        // Tokens count frames (consecutive), not ticks.
        let frame = FRAME.fetch_add(1, Ordering::Relaxed) + 1;
        pace::begun();
        frame_began();
        if !token.is_null() {
            // SAFETY: checked non-null; the title passes its token.
            unsafe { token.write(frame) };
        }
    }
    #[cfg(feature = "diagnostics")]
    tracing::debug!(
        kind,
        timeout_ms,
        flags,
        hr,
        tick,
        wait_us = wait.as_micros() as u64,
        frame = current(),
        "frame wait"
    );
    hr
}

/// Draws of the most recent frame (draws run on the host between two frame
/// beginnings), set when the title begins a frame (`VICTORY_FPS`).
static PRESENTED_DRAWS: AtomicU32 = AtomicU32::new(0);

/// The draw total when the last frame began.
static DRAWN_AT_FRAME: AtomicU64 = AtomicU64::new(0);

/// A frame begins (an origin wait made a new token): the per-frame draw
/// count light frames are told by.
fn frame_began() {
    if rate() == Rate::Title {
        return;
    }
    #[cfg(windows)]
    {
        let drawn = crate::draw::drawn();
        let before = DRAWN_AT_FRAME.swap(drawn, Ordering::Relaxed);
        let draws = drawn.saturating_sub(before).min(u64::from(u32::MAX)) as u32;
        PRESENTED_DRAWS.store(draws, Ordering::Relaxed);
        count_light(draws);
    }
}

/// How even the frames are (`VICTORY_TIMER_LOG=1`): the times between frame
/// beginnings, logged every 5 s by bands, with the pairs of a short frame
/// next to a long one (a 16/33 alternation shows as many of them).
mod pace {
    use std::sync::Mutex;
    use std::time::Duration;
use crate::clock::Instant;

    /// Upper edges of the bands, in milliseconds (the last band is open).
    const BANDS: [f64; 6] = [12.0, 20.0, 28.0, 38.0, 55.0, 70.0];

    struct Stats {
        since: Instant,
        last: Option<Instant>,
        last_ms: f64,
        bands: [u32; 7],
        sum_ms: f64,
        max_ms: f64,
        n: u32,
        alternations: u32,
    }

    static STATS: Mutex<Option<Stats>> = Mutex::new(None);

    fn on() -> bool {
        static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ON.get_or_init(|| std::env::var("VICTORY_TIMER_LOG").is_ok_and(|v| v.trim() == "1"))
    }

    pub(super) fn begun() {
        if !on() {
            return;
        }
        let now = Instant::now();
        let mut stats = STATS.lock().unwrap_or_else(|e| e.into_inner());
        let s = stats.get_or_insert_with(|| Stats {
            since: now,
            last: None,
            last_ms: 0.0,
            bands: [0; 7],
            sum_ms: 0.0,
            max_ms: 0.0,
            n: 0,
            alternations: 0,
        });
        if let Some(last) = s.last.replace(now) {
            let ms = (now - last).as_secs_f64() * 1e3;
            let band = BANDS
                .iter()
                .position(|&edge| ms < edge)
                .unwrap_or(BANDS.len());
            s.bands[band] += 1;
            s.sum_ms += ms;
            s.max_ms = s.max_ms.max(ms);
            if s.n > 0 && (ms < 20.0 && s.last_ms > 28.0 || ms > 28.0 && s.last_ms < 20.0) {
                s.alternations += 1;
            }
            s.last_ms = ms;
            s.n += 1;
        }
        if now - s.since >= Duration::from_secs(5) && s.n > 0 {
            tracing::info!(
                frames = s.n,
                mean_ms = format_args!("{:.2}", s.sum_ms / f64::from(s.n)),
                max_ms = format_args!("{:.1}", s.max_ms),
                bands = ?s.bands,
                alternations = s.alternations,
                "frame pacing: times between frame beginnings (bands <12, <20, <28, <38, <55, <70, more ms)"
            );
            s.since = now;
            s.bands = [0; 7];
            s.sum_ms = 0.0;
            s.max_ms = 0.0;
            s.n = 0;
            s.alternations = 0;
        }
    }
}

/// Device method: no statistics are kept, so none are returned.
pub(crate) extern "system" fn statistics(
    _: This,
    _token: u64,
    _kinds: u32,
    count: *mut u32,
    _out: *mut u8,
) -> HRESULT {
    if !count.is_null() {
        // SAFETY: checked non-null.
        unsafe { count.write(0) };
    }
    S_OK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fps_switch_values() {
        assert_eq!(rate_from(None, None), Rate::Title);
        assert_eq!(rate_from(Some(""), Some("all")), Rate::Title);
        assert_eq!(rate_from(Some("fast"), None), Rate::Title);
        let light = |least, draws| Rate::Light { least, draws };
        assert_eq!(
            rate_from(Some("0"), None),
            light(Duration::ZERO, LIGHT_DRAWS)
        );
        assert_eq!(
            rate_from(Some(" 60 "), Some("40")),
            light(Duration::from_nanos(16_666_666), 40)
        );
        assert_eq!(
            rate_from(Some("120"), Some(" all ")),
            light(Duration::from_nanos(8_333_333), u32::MAX)
        );
        assert_eq!(
            rate_from(Some("30"), Some("many")),
            light(Duration::from_nanos(33_333_333), LIGHT_DRAWS)
        );
        // And back to the rate given, for the simulation's shortest step.
        for fps in [0, 30, 60, 120, 144, 240] {
            let Rate::Light { least, .. } = rate_from(Some(&fps.to_string()), None) else {
                panic!("{fps}: not light");
            };
            assert_eq!(fps_of(least), fps);
        }
    }

    #[test]
    fn light_frames_begin_after_a_run_and_end_at_once() {
        let mut run = 0;
        for _ in 0..LIGHT_AFTER {
            run = next_run(run, 12, LIGHT_DRAWS);
        }
        assert_eq!(run, LIGHT_AFTER);
        // One frame of the world's draws ends the run.
        assert_eq!(next_run(run, 4_700, LIGHT_DRAWS), 0);
        // At the limit is still light; every frame when the limit is `all`.
        assert_eq!(next_run(0, LIGHT_DRAWS, LIGHT_DRAWS), 1);
        assert_eq!(next_run(0, 4_700, u32::MAX), 1);
        assert_eq!(next_run(u32::MAX, 0, LIGHT_DRAWS), u32::MAX);
    }

    #[test]
    fn light_waits_hold_frames_to_the_least_time() {
        // (The vblank kind: the tick test below uses origin and flip.)
        const VBLANK: u32 = 1;
        let least = Duration::from_millis(20);
        let long = Duration::from_secs(5);
        let mut slept = Duration::ZERO;
        let _ = light_wait(VBLANK, least, long, &mut slept);
        // The next one ends `least` after the last, not on a tick.
        let before = Instant::now();
        assert_eq!(light_wait(VBLANK, least, long, &mut slept), S_OK);
        let took = before.elapsed();
        assert!(took >= Duration::from_millis(15), "{took:?}");
        // A poll at once after it: not due yet.
        assert_eq!(
            light_wait(VBLANK, least, Duration::ZERO, &mut slept),
            TIMEOUT
        );
        // Not held (`VICTORY_FPS=0`): at once, even for a poll.
        let before = Instant::now();
        assert_eq!(
            light_wait(VBLANK, Duration::ZERO, Duration::ZERO, &mut slept),
            S_OK
        );
        assert!(before.elapsed() < Duration::from_millis(500));
    }

    #[test]
    fn the_switch_reads_milliseconds() {
        assert_eq!(parse_ms("16.667"), Some(Duration::from_micros(16_667)));
        assert_eq!(parse_ms(" 8.333 "), Some(Duration::from_micros(8_333)));
        assert_eq!(parse_ms("0"), Some(Duration::ZERO));
        assert_eq!(parse_ms("-1"), None);
        assert_eq!(parse_ms("1001"), None);
        assert_eq!(parse_ms("NaN"), None);
        assert_eq!(parse_ms("fast"), None);
    }

    #[test]
    fn waits_end_on_ticks_and_count_frames() {
        let null = std::ptr::null();
        assert_eq!(set_interval(null, null, 2_000, 1, 0), S_OK);
        let mut first = 0;
        assert_eq!(wait(null, 0, 1_000, std::ptr::null(), 0, &mut first), S_OK);
        let before = Instant::now();
        let mut second = 0;
        assert_eq!(wait(null, 0, 1_000, std::ptr::null(), 0, &mut second), S_OK);
        assert!(second > first);
        // At the tick, not at the time-out (a busy PC may wake it late).
        assert!(before.elapsed() <= Duration::from_millis(500));
        assert_eq!(wait(null, 0, 0, std::ptr::null(), 0, &mut second), TIMEOUT);
        // Tokens count frames, a frame started early on a time-out too.
        let mut early = 0;
        let flags = TOKEN_ON_TIMEOUT;
        assert_eq!(
            wait(null, 0, 0, std::ptr::null(), flags, &mut early),
            TIMEOUT
        );
        let mut next = 0;
        assert_eq!(wait(null, 0, 1_000, std::ptr::null(), 0, &mut next), S_OK);
        assert!(early == second + 1 && next == early + 1);
        assert!(LAST[0].load(Ordering::Relaxed) >= 2);

        // The title's loop (the clock is global, so in the same test): an
        // origin poll that times out (and starts the frame), then a
        // blocking flip wait. Each flip takes its own tick.
        const FLIP: u32 = 2;
        // (The ticks are far apart, and it may take a few tries: a busy PC
        // wakes a wait tens of milliseconds late at times.)
        assert_eq!(set_interval(null, null, 60_000, 3, 0), S_OK);
        let mut token = 0;
        let mut four = || -> Vec<u64> {
            (0..4)
                .map(|_| {
                    let _ = wait(null, 0, 0, std::ptr::null(), TOKEN_ON_TIMEOUT, &mut token);
                    assert_eq!(
                        wait(null, FLIP, u32::MAX, std::ptr::null(), 0, &mut token),
                        S_OK
                    );
                    LAST[2].load(Ordering::Relaxed)
                })
                .collect()
        };
        let mut flips = four();
        for _ in 0..10 {
            if flips.windows(2).all(|w| w[1] == w[0] + 1) {
                break;
            }
            flips = four();
        }
        assert!(flips.windows(2).all(|w| w[1] == w[0] + 1), "{flips:?}");
        // Even when a flip wait begins on the tick another just ended on.
        let (tick, _) = next_tick(FLIP);
        assert!(tick > flips[3]);
    }
}
