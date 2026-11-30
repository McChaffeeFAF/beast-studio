//! Tempo and beat grid of a render or an audio file: what `analyze what: ["tempo"]` reports.
//!
//! The tempo itself comes from [`crate::tempo`] (one estimator for samples and songs). On
//! top of it this module reads the *grid*:
//!
//! 1. **refined tempo:** the estimator's 0.05 BPM grid is too coarse over minutes (0.05 BPM
//!    at 115 BPM is 0.13 s after five minutes), so the tempo is refined by maximising the
//!    phase coherence of the onsets: with period `T`, the weighted mean of `exp(2πi·t/T)`
//!    over the onsets is large exactly when they sit on a grid of that period. The search
//!    covers ±1% around the estimate, coarse then fine (0.0005 BPM);
//! 2. **first beat:** the angle of that mean is the grid phase, so `first_beat_s` is the time
//!    of the first grid line from the start of the audio (-¼ beat ≤ t < ¾ beat). Onsets are
//!    weighted by the square of their strength (relative to the strongest), so the kick and
//!    snare outvote hi-hat subdivisions;
//! 3. **downbeat:** each grid beat is assigned to one of `beats_per_bar` beat
//!    slots (grid beat index modulo the bar length). The slot whose beats are loudest (RMS from
//!    10 ms before to 50 ms after each grid line, averaged, read from the audio so a hit at
//!    the very start of the file counts) is the guess for beat 1; its
//!    confidence is the gap to the runner-up, and with no clear accent the first grid beat is
//!    assumed to be beat 1;
//! 4. **drift:** the same estimate on windows of about 30 s (the last one absorbs a
//!    remainder shorter than half a window). A steady click spreads less than 0.5%; a live
//!    performance drifts by a few percent; a tempo change shows as a step. Each window also
//!    reports how far its onsets sit from the *whole-song* grid, so slow drift shows as a
//!    growing `phase_vs_grid_ms` even when the tempo reads the same. Only *reliable* windows
//!    are judged: one with hardly any hits, or hits far below the song's loudest (a drumless
//!    breakdown, a pad), reads an arbitrary tempo, so it is listed with the reason it was
//!    skipped and left out of the verdict.
//!
//! Onset times are placed at the *start of the attack* ([`attack_start`]), not at the frame
//! the detector fired on or at the point where the amplitude rises fastest (which, for a
//! kick with a soft attack, is several milliseconds in): a beat grid built on late onsets
//! puts layered parts out of phase.

use crate::tempo::{self, Alternative};
use ph_dsp::onset;
use serde::Serialize;

/// Window of the drift measurement, in seconds.
pub const DRIFT_WINDOW_S: f64 = 30.0;

/// Spread of window tempos (relative to their median) under which the tempo is called steady.
const STEADY_PCT: f64 = 0.5;
/// Spread under which it is called drifting; beyond it the tempo changes.
const DRIFT_PCT: f64 = 3.0;
/// A beat of the bar must be at least this much stronger than the runner-up (relative to its
/// own strength) to be taken as the downbeat.
const MIN_ACCENT: f64 = 0.08;
/// Windows below this confidence are left out of the spread (but still listed).
const MIN_WINDOW_CONFIDENCE: f64 = 0.4;
/// A window whose strongest onset is below this fraction of the song's strongest has no hits
/// worth reading a tempo from (a pad or a lone cymbal in a breakdown).
const MIN_WINDOW_LEVEL: f64 = 0.15;
/// A window needs at least this many onsets, and this fraction of its beats.
const MIN_WINDOW_ONSETS: usize = 8;
const MIN_WINDOW_ONSET_RATIO: f64 = 0.2;
/// The attack of an onset starts where the 1 ms RMS envelope first reaches this fraction of
/// the attack's peak.
const ATTACK_FRACTION: f64 = 0.1;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BeatGrid {
    /// Beats per minute, refined against the onsets.
    pub bpm: f64,
    /// 0..1, from the estimator (above about 0.5 is reliable).
    pub confidence: f64,
    /// Half and double readings with their scores relative to `bpm` (1.0 = as good).
    pub alternatives: Vec<Alternative>,
    /// When the audio is a loop of a whole number of beats: that number (samples only).
    pub loop_beats: Option<u32>,
    /// Set when the reading was moved an octave: the estimator takes the faster pulse when
    /// hi-hats or eighth notes mark it clearly, and 8th-note hats put a 100 BPM loop at 200.
    /// Where its own beat-comb score for the half or double reading is at least
    /// [`OCTAVE_SWITCH`] times the winner's, that reading is reported instead, and the note
    /// names both. The grid is right either way.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub octave_note: Option<String>,
    pub beat_period_s: f64,
    /// Time of the first grid beat, seconds from the start of the audio: 0 up to three
    /// quarters of a beat, or slightly negative when the audio starts just after a beat.
    pub first_beat_s: f64,
    /// Time of the first detected onset, seconds.
    pub first_onset_s: f64,
    pub onsets: usize,
    pub downbeat: Downbeat,
    pub drift: Drift,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Downbeat {
    pub beats_per_bar: u32,
    /// Which beat of the bar the first grid beat is (1 = it is a downbeat).
    pub first_beat_is_beat: u32,
    /// Time of the first bar start on the grid, seconds.
    pub first_downbeat_s: f64,
    /// 0..1: how much stronger the chosen beat is than the runner-up.
    pub confidence: f64,
    /// `accent` (one beat of the bar is clearly stronger) or `assumed` (no clear accent: the
    /// first grid beat is taken as beat 1).
    pub basis: &'static str,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Drift {
    pub window_s: f64,
    pub windows: Vec<WindowTempo>,
    /// Windows judged (the others are listed with `skipped`).
    pub windows_used: usize,
    /// Highest minus lowest window tempo (the windows used only).
    pub spread_bpm: f64,
    /// The spread as a percentage of the median window tempo.
    pub spread_pct: f64,
    /// `steady`, `drifting` (a few percent) or `changing` (tempo steps or a free performance),
    /// judged on the windows used; `unclear` when the audio has several windows but fewer
    /// than two are reliable (no hits to compare).
    pub verdict: &'static str,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WindowTempo {
    pub from_s: f64,
    pub to_s: f64,
    /// The window's own tempo; `None` when it has no onsets at all.
    pub bpm: Option<f64>,
    pub confidence: f64,
    /// Mean offset of the window's onsets from the whole-song grid, ms: positive = late.
    /// `None` when the window has too few onsets, or is skipped.
    pub phase_vs_grid_ms: Option<f64>,
    /// Whether the window counts towards the verdict.
    pub used: bool,
    /// Why a skipped window was left out: `no onsets`, `too few onsets`, `quiet` (its hits
    /// are far below the song's) or `low confidence`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ProjectComparison {
    pub project_bpm: f64,
    pub measured_bpm: f64,
    /// Measured minus project, BPM (measured at the nearest octave when it reads half or double).
    pub difference_bpm: f64,
    /// `matches`, `half`, `double` or `differs`.
    pub relation: &'static str,
    /// Offset of the first grid beat from the project grid (the start of the range), ms,
    /// signed: positive = the audio's beats come late.
    pub grid_offset_ms: f64,
    /// One sentence for the agent.
    pub summary: String,
}

/// The estimator's own beat-comb score for the half or double reading must be at least this
/// many times the winner's for the grid to move an octave.
const OCTAVE_SWITCH: f64 = 1.25;

/// The tempo, alternatives and a note, after moving an octave where the estimator's own
/// score says the other reading is clearly better than the one its pulse rule picked.
fn resolve_octave(est: &tempo::TempoEstimate) -> Octave {
    let best = est
        .alternatives
        .iter()
        .filter(|a| a.score >= OCTAVE_SWITCH && (tempo::MIN_BPM..=tempo::MAX_BPM).contains(&a.bpm))
        .max_by(|a, b| a.score.total_cmp(&b.score));
    let unchanged = || Octave {
        bpm: est.bpm,
        alternatives: est.alternatives.clone(),
        loop_beats: est.loop_beats,
        note: None,
    };
    let Some(alt) = best else {
        return unchanged();
    };
    // a loop snapped to whole beats keeps a whole number of beats at the new tempo
    let loop_beats = match est.loop_beats {
        None => None,
        Some(b) => {
            let nb = b as f64 * alt.bpm / est.bpm;
            if nb >= 1.0 && (nb - nb.round()).abs() < 0.01 {
                Some(nb.round() as u32)
            } else {
                return unchanged();
            }
        }
    };
    let mut alternatives = vec![Alternative {
        bpm: est.bpm,
        score: round(1.0 / alt.score, 3),
    }];
    alternatives.extend(
        est.alternatives
            .iter()
            .filter(|a| a.bpm != alt.bpm)
            .map(|a| Alternative {
                bpm: a.bpm,
                score: round(a.score / alt.score, 3),
            }),
    );
    let note = format!(
        "reads {} BPM, not the faster {} BPM the estimator's pulse rule picked: its beat-comb score is {:.2} times as high (hi-hats or eighth notes mark the faster pulse). If the music is felt at {} BPM, use that; the beat grid fits both",
        alt.bpm, est.bpm, alt.score, est.bpm
    );
    Octave {
        bpm: alt.bpm,
        alternatives,
        loop_beats,
        note: Some(note),
    }
}

struct Octave {
    bpm: f64,
    alternatives: Vec<Alternative>,
    loop_beats: Option<u32>,
    note: Option<String>,
}

/// Onset times (seconds) with weights.
struct Pulse {
    t: Vec<f64>,
    /// Weight for the phase: the squared relative onset strength.
    w: Vec<f64>,
}

/// Tempo and beat grid of audio (`[channel][frame]`). `beats_per_bar` is the numerator the
/// downbeat is searched over (4 when unknown); `snap_loops` lets a whole-number-of-beats
/// length snap the tempo (right for a sample, wrong for a song). `None` for audio shorter
/// than a second or without onsets.
pub fn analyze(
    channels: &[Vec<f32>],
    sample_rate: f64,
    beats_per_bar: u32,
    snap_loops: bool,
) -> Option<BeatGrid> {
    let sr = sample_rate.max(1.0);
    let x = onset::mono(channels);
    let seconds = x.len() as f64 / sr;
    let bpb = beats_per_bar.clamp(1, 16);
    let (est, strength) = tempo::estimate_full(channels, sr, snap_loops)?;
    let Octave {
        bpm: est_bpm,
        alternatives,
        loop_beats,
        note: octave_note,
    } = resolve_octave(&est);
    let gmax = peak_strength(&strength);
    let pulse = pulse_of(&est.onsets, &strength, &x, sr, 0.0, gmax);
    // a loop snapped to whole beats starts the search at its snapped tempo; the refinement
    // only moves away from it when the onsets line up better (a lead-in before the first
    // beat makes the file longer than its beats)
    let bpm = refine(&pulse, est_bpm).0;
    let period = 60.0 / bpm;
    // a grid beat up to a quarter beat before the start of the audio (the file begins just
    // after its first beat) is a small negative offset, not a late one a whole beat on
    let phase = {
        let p = phase_of(&pulse, period).0.rem_euclid(period);
        if p >= 0.75 * period { p - period } else { p }
    };
    let downbeat = downbeat_of(&x, sr, period, phase, bpb);
    let drift = drift_of(&x, sr, bpm, phase, seconds, est.confidence, gmax);
    Some(BeatGrid {
        bpm: round(bpm, 3),
        confidence: est.confidence,
        octave_note,
        alternatives,
        loop_beats,
        beat_period_s: round(period, 5),
        first_beat_s: round(phase, 4),
        first_onset_s: round(pulse.t.first().copied().unwrap_or(0.0), 4),
        onsets: est.onsets.len(),
        downbeat,
        drift,
    })
}

impl BeatGrid {
    /// How the measured grid compares with the project's tempo and its grid (a render that
    /// starts at the project's bar line has its first beat at 0).
    pub fn compare_with_project(&self, project_bpm: f64) -> ProjectComparison {
        let measured = self.bpm;
        let tol = (0.005 * project_bpm).max(0.2);
        let (relation, at_octave) = if (measured - project_bpm).abs() <= tol {
            ("matches", measured)
        } else if (measured / 2.0 - project_bpm).abs() <= tol {
            ("double", measured / 2.0)
        } else if (measured * 2.0 - project_bpm).abs() <= 2.0 * tol {
            ("half", measured * 2.0)
        } else {
            ("differs", measured)
        };
        let diff = at_octave - project_bpm;
        // signed offset of the first grid beat from the nearest project beat line
        let period = self.beat_period_s.max(1e-6);
        let mut off = self.first_beat_s % period;
        if off > period / 2.0 {
            off -= period;
        }
        let grid_offset_ms = round(off * 1000.0, 1);
        let low = if self.confidence < 0.4 {
            " (low confidence)"
        } else {
            ""
        };
        let summary = match relation {
            "matches" => format!(
                "matches the project tempo ({project_bpm} BPM; measured {measured}{low}); first beat {grid_offset_ms} ms from the project grid"
            ),
            "double" => format!(
                "reads {measured} BPM, double the project tempo of {project_bpm}: the estimator locked onto the double-time pulse{low}"
            ),
            "half" => format!(
                "reads {measured} BPM, half the project tempo of {project_bpm}: the estimator locked onto the half-time pulse{low}"
            ),
            _ => format!(
                "differs from the project tempo by {:.2} BPM (measured {measured}, project {project_bpm}{low})",
                diff.abs()
            ),
        };
        ProjectComparison {
            project_bpm,
            measured_bpm: measured,
            difference_bpm: round(diff, 3),
            relation,
            grid_offset_ms,
            summary,
        }
    }

    /// Where bar 1 starts on the measured grid, seconds: bar-aligned analysis of a sample uses
    /// it as time zero.
    pub fn bar_start_s(&self) -> f64 {
        self.downbeat.first_downbeat_s
    }
}

fn round(x: f64, places: i32) -> f64 {
    crate::round(x, places)
}

/// The strongest onset-strength value.
fn peak_strength(s: &onset::Strength) -> f64 {
    s.values.iter().copied().fold(0.0f32, f32::max).max(1e-9) as f64
}

/// Onsets with weights: the square of the strongest onset-strength value near the onset,
/// relative to `gmax` (the song's strongest, so a window of quiet hits weighs little). `x` is
/// the mono audio the onsets index; times are moved to the start of the attack and shifted
/// by `offset_s` (a window inside a longer file).
fn pulse_of(
    onsets: &[u64],
    s: &onset::Strength,
    x: &[f32],
    sr: f64,
    offset_s: f64,
    gmax: f64,
) -> Pulse {
    let mut t = Vec::with_capacity(onsets.len());
    let mut w = Vec::with_capacity(onsets.len());
    for &o in onsets {
        // frame k covers samples k·HOP .. k·HOP + FRAME, so the flux peak of an onset at
        // sample o lies a few frames before and one after o / HOP
        let k = o as usize / onset::HOP;
        let (lo, hi) = (
            k.saturating_sub(4),
            (k + 2).min(s.values.len().saturating_sub(1)),
        );
        let m = s.values[lo..=hi.max(lo)]
            .iter()
            .copied()
            .fold(0.0f32, f32::max) as f64
            / gmax;
        t.push(attack_start(x, sr, o) + offset_s);
        w.push(m * m);
    }
    Pulse { t, w }
}

/// The start of the attack near sample `pos` (an onset the detector placed where the energy
/// rises fastest), in seconds: the first point of the rise at which the 1 ms RMS envelope is
/// [`ATTACK_FRACTION`] of the attack's peak. The walk back from the peak tolerates 3 ms
/// below that level, so the zero crossings of a bass sine do not cut it short; when it never
/// finds a quiet start (the onset sits on the tail of a louder sound) the detector's own
/// position stands.
fn attack_start(x: &[f32], sr: f64, pos: u64) -> f64 {
    let pos = pos as usize;
    let at = |s: f64| (s * sr) as usize;
    let w = at(0.001).max(8);
    let lo = pos.saturating_sub(at(0.040) + w);
    let hi = (pos + at(0.030) + w).min(x.len());
    if hi < lo + 4 * w {
        return pos as f64 / sr;
    }
    // prefix sums of squares: the RMS of any window is two lookups
    let mut cum = Vec::with_capacity(hi - lo + 1);
    let mut acc = 0.0f64;
    cum.push(0.0);
    for v in &x[lo..hi] {
        acc += (*v as f64) * (*v as f64);
        cum.push(acc);
    }
    // envelope at sample `i` (absolute): a window centred on it
    let env = |i: usize| -> f64 {
        let a = i.saturating_sub(w / 2).max(lo) - lo;
        let b = (i + w / 2).min(hi) - lo;
        ((cum[b] - cum[a]) / (b - a).max(1) as f64).sqrt()
    };
    let pk_lo = pos.saturating_sub(at(0.005)).max(lo + w);
    let pk_hi = (pos + at(0.030)).min(hi - w);
    if pk_hi <= pk_lo {
        return pos as f64 / sr;
    }
    let (mut peak_i, mut peak) = (pk_lo, 0.0f64);
    for i in pk_lo..pk_hi {
        let e = env(i);
        if e > peak {
            (peak_i, peak) = (i, e);
        }
    }
    if peak <= 1e-7 {
        return pos as f64 / sr;
    }
    let thr = ATTACK_FRACTION * peak;
    let (gap, floor) = (at(0.003), lo + w);
    let (mut start, mut quiet) = (peak_i, 0usize);
    let mut i = peak_i;
    while i > floor {
        i -= 1;
        if env(i) > thr {
            start = i;
            quiet = 0;
        } else {
            quiet += 1;
            if quiet > gap {
                return start as f64 / sr;
            }
        }
    }
    // the envelope never fell below the level before the search began
    pos as f64 / sr
}

/// Weighted circular mean of the onset times at `period`: (phase in seconds, in
/// -period/2..period/2, and the coherence 0..1).
fn phase_of(p: &Pulse, period: f64) -> (f64, f64) {
    let (mut c, mut s, mut sum) = (0.0, 0.0, 0.0);
    for (t, w) in p.t.iter().zip(&p.w) {
        let a = std::f64::consts::TAU * t / period;
        c += w * a.cos();
        s += w * a.sin();
        sum += w;
    }
    if sum <= 0.0 {
        return (0.0, 0.0);
    }
    (
        s.atan2(c) / std::f64::consts::TAU * period,
        (c * c + s * s).sqrt() / sum,
    )
}

/// Refines `bpm` within ±1% by maximising the phase coherence; returns (bpm, coherence).
fn refine(p: &Pulse, bpm: f64) -> (f64, f64) {
    if p.t.len() < 4 {
        return (bpm, 0.0);
    }
    let coherence = |b: f64| phase_of(p, 60.0 / b).1;
    let mut best = (bpm, coherence(bpm));
    let (lo, hi) = (bpm * 0.99, bpm * 1.01);
    let mut b = lo;
    while b <= hi {
        let r = coherence(b);
        if r > best.1 {
            best = (b, r);
        }
        b += 0.01;
    }
    let (centre, mut best) = (best.0, best);
    let mut b = centre - 0.01;
    while b <= centre + 0.01 {
        let r = coherence(b);
        if r > best.1 {
            best = (b, r);
        }
        b += 0.0005;
    }
    best
}

/// Loudness at every grid line (RMS from 10 ms before to 50 ms after it), averaged per beat
/// slot. Read from the audio rather than from detected onsets, so a hit at the very start of
/// the file (which no onset detector can see) still counts.
fn downbeat_of(x: &[f32], sr: f64, period: f64, phase: f64, bpb: u32) -> Downbeat {
    let bpb_u = bpb as usize;
    let seconds = x.len() as f64 / sr;
    let beats = (((seconds - phase) / period).floor().max(0.0) as usize) + 1;
    let mut sum = vec![0.0f64; bpb_u];
    for n in 0..beats {
        let t = phase + n as f64 * period;
        let a = (((t - 0.010).max(0.0)) * sr) as usize;
        let b = (((t + 0.050) * sr) as usize).min(x.len());
        if b > a {
            let ms = x[a..b].iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / (b - a) as f64;
            sum[n % bpb_u] += ms.sqrt();
        }
    }
    // beats in each slot (the audio need not hold a whole number of bars)
    let count = |k: usize| (beats + bpb_u - 1 - k) / bpb_u;
    let mean: Vec<f64> = (0..bpb_u)
        .map(|k| sum[k] / count(k).max(1) as f64)
        .collect();
    let (best, &top) = mean
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1).then(b.0.cmp(&a.0)))
        .expect("at least one slot");
    let second = mean
        .iter()
        .enumerate()
        .filter(|(k, _)| *k != best)
        .map(|(_, v)| *v)
        .fold(0.0, f64::max);
    let confidence = if bpb_u == 1 || top <= 0.0 {
        0.0
    } else {
        ((top - second) / top).clamp(0.0, 1.0)
    };
    // equal strengths (a kick on every beat) say nothing about the bar: keep the grid's start
    let best = if confidence < MIN_ACCENT { 0 } else { best };
    Downbeat {
        beats_per_bar: bpb,
        first_beat_is_beat: ((bpb_u - best) % bpb_u) as u32 + 1,
        first_downbeat_s: round(phase + best as f64 * period, 4),
        confidence: round(confidence, 3),
        basis: if confidence < MIN_ACCENT {
            "assumed"
        } else {
            "accent"
        },
    }
}

fn drift_of(
    x: &[f32],
    sr: f64,
    bpm: f64,
    phase: f64,
    seconds: f64,
    confidence: f64,
    gmax: f64,
) -> Drift {
    let w = DRIFT_WINDOW_S;
    // window edges: whole windows, the remainder joins the last one unless it is half a
    // window or more
    let mut edges = vec![0.0];
    if seconds >= 1.5 * w {
        let mut n = (seconds / w).floor() as usize;
        if seconds - n as f64 * w >= 0.5 * w {
            n += 1;
        }
        let step = seconds / n as f64;
        edges.extend((1..=n).map(|i| i as f64 * step));
    } else {
        edges.push(seconds);
    }
    let period = 60.0 / bpm;
    let mut windows = Vec::new();
    // one window is the whole audio: nothing to measure again
    let whole = edges.len() == 2;
    if whole {
        windows.push(WindowTempo {
            from_s: 0.0,
            to_s: round(seconds, 2),
            bpm: Some(round(bpm, 3)),
            confidence,
            phase_vs_grid_ms: Some(0.0),
            used: true,
            skipped: None,
        });
    }
    for pair in edges.windows(2).filter(|_| !whole) {
        let (a, b) = (pair[0], pair[1]);
        let seg = &x[((a * sr) as usize).min(x.len())..((b * sr) as usize).min(x.len())];
        let (from_s, to_s) = (round(a, 2), round(b, 2));
        let Some((est, strength)) = tempo::estimate_full(&[seg.to_vec()], sr, false) else {
            windows.push(WindowTempo {
                from_s,
                to_s,
                bpm: None,
                confidence: 0.0,
                phase_vs_grid_ms: None,
                used: false,
                skipped: Some("no onsets"),
            });
            continue;
        };
        let pulse = pulse_of(&est.onsets, &strength, seg, sr, a, gmax);
        let wbpm = refine(&pulse, est.bpm).0;
        // reliable: enough hits, loud enough against the song's, and a clear tempo
        let level = peak_strength(&strength) / gmax;
        let beats = (b - a) * bpm / 60.0;
        let skipped = if est.onsets.len() < MIN_WINDOW_ONSETS
            || (est.onsets.len() as f64) < MIN_WINDOW_ONSET_RATIO * beats
        {
            Some("too few onsets")
        } else if level < MIN_WINDOW_LEVEL {
            Some("quiet")
        } else if est.confidence < MIN_WINDOW_CONFIDENCE {
            Some("low confidence")
        } else {
            None
        };
        let phase_ms = (skipped.is_none() && pulse.t.len() >= 4).then(|| {
            // the window's mean onset phase at the *global* period, against the global phase
            let (ph, _) = phase_of(&pulse, period);
            let mut d = (ph - phase).rem_euclid(period);
            if d > period / 2.0 {
                d -= period;
            }
            round(d * 1000.0, 1)
        });
        windows.push(WindowTempo {
            from_s,
            to_s,
            bpm: Some(round(wbpm, 3)),
            confidence: est.confidence,
            phase_vs_grid_ms: phase_ms,
            used: skipped.is_none(),
            skipped,
        });
    }
    let mut firm: Vec<f64> = windows
        .iter()
        .filter(|w| w.used)
        .filter_map(|w| w.bpm)
        .collect();
    let windows_used = firm.len();
    firm.sort_by(f64::total_cmp);
    // fewer than two judged windows say nothing about drift (the skipped ones are listed
    // with their reasons)
    let (spread, pct) = match (firm.first(), firm.last()) {
        (Some(lo), Some(hi)) if firm.len() >= 2 => {
            let median = firm[firm.len() / 2];
            (hi - lo, (hi - lo) / median * 100.0)
        }
        _ => (0.0, 0.0),
    };
    let verdict = if windows_used < 2 && windows.len() > 1 {
        // nothing to compare: say so rather than call it steady
        "unclear"
    } else if pct < STEADY_PCT {
        "steady"
    } else if pct < DRIFT_PCT {
        "drifting"
    } else {
        "changing"
    };
    Drift {
        window_s: w,
        windows,
        windows_used,
        spread_bpm: round(spread, 3),
        spread_pct: round(pct, 2),
        verdict,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f64 = 48_000.0;

    /// A click is a 3 ms decaying burst (200 Hz boom plus noise), so the detector has an
    /// attack to find. `times` in seconds, `accents` scale each click.
    fn clicks(times: &[(f64, f32)], seconds: f64) -> Vec<f32> {
        let n = (seconds * SR) as usize;
        let mut out = vec![0.0f32; n];
        let mut seed = 99u32;
        for &(t, amp) in times {
            let start = (t * SR) as usize;
            for i in 0..(0.06 * SR) as usize {
                if start + i >= n {
                    break;
                }
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let noise = (seed >> 8) as f32 / 8_388_608.0 - 1.0;
                let env = (-(i as f32) / (0.012 * SR as f32)).exp();
                let tone = (std::f32::consts::TAU * 180.0 * i as f32 / SR as f32).sin();
                out[start + i] += amp * env * (0.7 * tone + 0.3 * noise);
            }
        }
        out
    }

    /// Steady clicks at `bpm`, the first at `offset` s, every fourth one accented.
    fn track(bpm: f64, offset: f64, seconds: f64) -> Vec<Vec<f32>> {
        let period = 60.0 / bpm;
        let times: Vec<(f64, f32)> = (0..)
            .map(|i| (offset + i as f64 * period, i))
            .take_while(|(t, _)| *t < seconds - 0.1)
            .map(|(t, i)| (t, if i % 4 == 0 { 0.9 } else { 0.5 }))
            .collect();
        vec![clicks(&times, seconds)]
    }

    #[test]
    fn steady_click_track_tempo_offset_and_downbeat() {
        let a = track(115.0, 0.012, 60.0);
        let g = analyze(&a, SR, 4, false).unwrap();
        assert!((g.bpm - 115.0).abs() < 0.02, "bpm {}", g.bpm);
        assert!((g.first_beat_s - 0.012).abs() < 0.004, "{}", g.first_beat_s);
        assert_eq!(g.downbeat.first_beat_is_beat, 1);
        assert!(g.downbeat.confidence > 0.1, "{:?}", g.downbeat);
        assert_eq!(g.drift.verdict, "steady", "{:?}", g.drift);
        assert_eq!(g.drift.windows.len(), 2);
        for w in &g.drift.windows {
            assert!(w.phase_vs_grid_ms.unwrap().abs() < 5.0, "{w:?}");
        }
    }

    #[test]
    fn offset_inside_the_beat_and_a_late_downbeat() {
        // first click 0.2 s in; the accent falls on the third click (beat 3 of the first bar)
        let period = 60.0 / 100.0;
        let times: Vec<(f64, f32)> = (0..40)
            .map(|i| {
                let amp = if (i + 2) % 4 == 0 { 0.9 } else { 0.5 };
                (0.2 + i as f64 * period, amp)
            })
            .collect();
        let a = vec![clicks(&times, 25.0)];
        let g = analyze(&a, SR, 4, false).unwrap();
        assert!((g.bpm - 100.0).abs() < 0.03, "{}", g.bpm);
        assert!((g.first_beat_s - 0.2).abs() < 0.005, "{}", g.first_beat_s);
        // accents on grid beats 2, 6, 10 ..: the first grid beat is beat 3 of its bar
        assert_eq!(g.downbeat.first_beat_is_beat, 3, "{:?}", g.downbeat);
        assert!(
            (g.downbeat.first_downbeat_s - (0.2 + 2.0 * period)).abs() < 0.006,
            "{:?}",
            g.downbeat
        );
    }

    #[test]
    fn a_two_bar_loop_that_starts_on_its_downbeat() {
        // eight clicks at 100 BPM, the first 12 ms into the file and accented, then the
        // fifth: the first click is at the very start, where no onset detector can see it
        let period = 0.6;
        let times: Vec<(f64, f32)> = (0..8)
            .map(|i| {
                (
                    0.012 + i as f64 * period,
                    if i % 4 == 0 { 0.9 } else { 0.4 },
                )
            })
            .collect();
        let a = vec![clicks(&times, 5.0)];
        let g = analyze(&a, SR, 4, true).unwrap();
        assert!((g.bpm - 100.0).abs() < 0.3, "{}", g.bpm);
        assert!((g.first_beat_s - 0.012).abs() < 0.006, "{}", g.first_beat_s);
        assert_eq!(g.downbeat.first_beat_is_beat, 1, "{:?}", g.downbeat);
        assert!(g.downbeat.first_downbeat_s < 0.03, "{:?}", g.downbeat);
        assert_eq!(g.downbeat.basis, "accent");
    }

    #[test]
    fn equal_beats_assume_the_first_grid_beat_is_beat_one() {
        let period = 60.0 / 120.0;
        let times: Vec<(f64, f32)> = (0..32).map(|i| (0.3 + i as f64 * period, 0.6)).collect();
        let a = vec![clicks(&times, 17.0)];
        let g = analyze(&a, SR, 4, false).unwrap();
        assert_eq!(g.downbeat.first_beat_is_beat, 1, "{:?}", g.downbeat);
        assert_eq!(g.downbeat.basis, "assumed");
    }

    #[test]
    fn tempo_change_shows_in_the_windows() {
        // 60 s at 100 BPM, then 60 s at 120 BPM
        let mut times: Vec<(f64, f32)> = Vec::new();
        let mut t = 0.05;
        let mut i = 0;
        while t < 60.0 {
            times.push((t, if i % 4 == 0 { 0.9 } else { 0.5 }));
            t += 0.6;
            i += 1;
        }
        while t < 119.9 {
            times.push((t, if i % 4 == 0 { 0.9 } else { 0.5 }));
            t += 0.5;
            i += 1;
        }
        let a = vec![clicks(&times, 120.0)];
        let g = analyze(&a, SR, 4, false).unwrap();
        assert_eq!(g.drift.verdict, "changing", "{:?}", g.drift);
        assert_eq!(g.drift.windows.len(), 4);
        assert!(
            (g.drift.windows[0].bpm.unwrap() - 100.0).abs() < 0.3,
            "{:?}",
            g.drift
        );
        assert!(
            (g.drift.windows[3].bpm.unwrap() - 120.0).abs() < 0.3,
            "{:?}",
            g.drift
        );
        assert!(g.drift.spread_bpm > 15.0);
    }

    #[test]
    fn slow_drift_is_visible_in_the_window_phases() {
        // 99 BPM for 90 s, then the whole song is read against its own grid: a click track a
        // hair slower in the second half drifts against the global grid
        let mut times: Vec<(f64, f32)> = Vec::new();
        let mut t = 0.1;
        let mut i = 0;
        while t < 89.5 {
            let p = if t < 45.0 { 60.0 / 100.0 } else { 60.0 / 99.0 };
            times.push((t, if i % 4 == 0 { 0.9 } else { 0.5 }));
            t += p;
            i += 1;
        }
        let a = vec![clicks(&times, 90.0)];
        let g = analyze(&a, SR, 4, false).unwrap();
        let ph: Vec<f64> = g
            .drift
            .windows
            .iter()
            .map(|w| w.phase_vs_grid_ms.unwrap())
            .collect();
        assert_eq!(ph.len(), 3);
        // the whole-song grid cannot follow both tempos, so the windows sit at visibly
        // different phases against it
        let spread = ph.iter().cloned().fold(f64::MIN, f64::max)
            - ph.iter().cloned().fold(f64::MAX, f64::min);
        assert!(spread > 30.0, "{ph:?}");
    }

    #[test]
    fn project_comparison_names_match_double_half_and_difference() {
        let a = track(120.0, 0.0, 30.0);
        let g = analyze(&a, SR, 4, false).unwrap();
        let m = g.compare_with_project(120.0);
        assert_eq!(m.relation, "matches", "{m:?}");
        assert!(m.summary.starts_with("matches the project tempo"), "{m:?}");
        assert!(m.grid_offset_ms.abs() < 4.0, "{m:?}");
        let d = g.compare_with_project(125.0);
        assert_eq!(d.relation, "differs");
        assert!(d.summary.contains("differs"), "{d:?}");
        assert!((d.difference_bpm + 5.0).abs() < 0.1);
        let dbl = g.compare_with_project(60.0);
        assert_eq!(dbl.relation, "double", "{dbl:?}");
        let half = g.compare_with_project(240.0);
        assert_eq!(half.relation, "half", "{half:?}");
    }

    /// A programmed drum stem: kick on every beat (a pitch-swept sine with a 4 ms attack
    /// ramp), snare on beats 2 and 4, eighth-note hats, the first kick at `offset` s. Bars
    /// listed in `gaps` (seconds ranges) are drumless: a soft pad and a lone cymbal swell.
    fn drum_stem(bpm: f64, offset: f64, seconds: f64, gaps: &[(f64, f64)]) -> Vec<Vec<f32>> {
        drum_stem_with(bpm, offset, seconds, gaps, 0.004)
    }

    /// [`drum_stem`] with the kick's attack ramp in seconds (a soft sub-bass kick ramps for
    /// 10 ms or more).
    fn drum_stem_with(
        bpm: f64,
        offset: f64,
        seconds: f64,
        gaps: &[(f64, f64)],
        attack: f64,
    ) -> Vec<Vec<f32>> {
        let n = (seconds * SR) as usize;
        let mut out = vec![0.0f32; n];
        let mut seed = 7u32;
        let mut noise = move || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / 8_388_608.0 - 1.0
        };
        let period = 60.0 / bpm;
        let in_gap = |t: f64| gaps.iter().any(|(a, b)| t >= *a && t < *b);
        let mut k = 0usize;
        loop {
            let t = offset + k as f64 * period;
            if t >= seconds - 0.3 {
                break;
            }
            let at = |dt: f64| ((t + dt) * SR) as usize;
            if !in_gap(t) {
                // kick: 4 ms attack ramp, sweep 150 -> 48 Hz
                let s0 = at(0.0);
                let mut phase = 0.0f64;
                for i in 0..(0.35 * SR) as usize {
                    if s0 + i >= n {
                        break;
                    }
                    let ts = i as f64 / SR;
                    let f = 48.0 + 102.0 * (-ts / 0.03).exp();
                    phase += std::f64::consts::TAU * f / SR;
                    let att = (ts / attack).min(1.0);
                    out[s0 + i] += (0.9 * att * (-ts / 0.12).exp() * phase.sin()) as f32;
                }
                if k % 2 == 1 {
                    let s1 = at(0.0);
                    for i in 0..(0.2 * SR) as usize {
                        if s1 + i >= n {
                            break;
                        }
                        let ts = i as f64 / SR;
                        let tone = (std::f64::consts::TAU * 190.0 * ts).sin() as f32;
                        out[s1 + i] +=
                            0.5 * ((-ts / 0.07).exp() as f32) * (0.6 * noise() + 0.4 * tone);
                    }
                }
                // hats on the eighths
                for h in 0..2 {
                    let s2 = at(h as f64 * period / 2.0);
                    let mut prev = 0.0f32;
                    for i in 0..(0.05 * SR) as usize {
                        if s2 + i >= n {
                            break;
                        }
                        let x = noise();
                        let hp = x - prev; // crude high-pass
                        prev = x;
                        out[s2 + i] += 0.18 * hp * (-(i as f32) / (0.012 * SR as f32)).exp();
                    }
                }
            }
            k += 1;
        }
        // drumless parts: a soft pad (two sines) with a slow swell
        for &(a, b) in gaps {
            let (s0, s1) = (((a * SR) as usize).min(n), ((b * SR) as usize).min(n));
            for (i, o) in out[s0..s1].iter_mut().enumerate() {
                let ts = i as f64 / SR;
                let swell = (ts / (b - a)).min(1.0) as f32;
                *o += 0.08
                    * swell
                    * ((std::f64::consts::TAU * 220.0 * ts).sin()
                        + (std::f64::consts::TAU * 277.2 * ts).sin()) as f32;
            }
        }
        vec![out]
    }

    #[test]
    fn drum_stem_first_beat_is_placed_at_the_attack() {
        // kicks with a 4 ms attack ramp and a low sweep: the point of fastest rise is later
        // than the start of the attack, and the grid must follow the start (M3/T8: the owner's
        // 115 BPM stem read 25 ms late)
        for offset in [0.012, 0.0373, 0.2, 0.4137] {
            let a = drum_stem(115.0, offset, 40.0, &[]);
            let g = analyze(&a, SR, 4, false).unwrap();
            assert!((g.bpm - 115.0).abs() < 0.02, "{}", g.bpm);
            let mut d = (g.first_beat_s - offset).rem_euclid(60.0 / 115.0);
            if d > 0.26 {
                d -= 60.0 / 115.0;
            }
            assert!(
                d.abs() < 0.002,
                "offset {offset}: first beat {}",
                g.first_beat_s
            );
        }
    }

    #[test]
    fn a_soft_kick_is_placed_at_its_attack_not_where_the_energy_peaks() {
        // a kick that ramps in over 14 ms with the snare and hats laid on its beats: the
        // detector's own onset (the fastest energy rise) sits well after the start
        let offset = 0.012;
        let a = drum_stem_with(115.0, offset, 40.0, &[], 0.014);
        let raw = crate::tempo::onsets(&a, SR, 0.5);
        // the detector's onsets against the true beats, over a stretch in the middle
        let period = 60.0 / 115.0;
        let lates: Vec<f64> = (8..24)
            .filter_map(|k| {
                let t = offset + k as f64 * period;
                raw.iter()
                    .map(|o| *o as f64 / SR - t)
                    .find(|d| d.abs() < 0.1)
            })
            .map(|d| d * 1000.0)
            .collect();
        let late_ms = lates.iter().sum::<f64>() / lates.len() as f64;
        let g = analyze(&a, SR, 4, false).unwrap();
        assert!(
            (g.first_beat_s - offset).abs() < 0.002,
            "first beat {} against the true {offset}",
            g.first_beat_s
        );
        assert!(
            late_ms > 3.0,
            "the detector's onset is late ({late_ms:.1} ms): the grid corrects it"
        );
    }

    #[test]
    fn hits_at_a_known_sample_give_a_first_beat_within_two_milliseconds() {
        for sample in [577usize, 1_791, 9_999, 19_201] {
            let offset = sample as f64 / SR;
            let a = track(100.0, offset, 30.0);
            let g = analyze(&a, SR, 4, false).unwrap();
            let period = 60.0 / g.bpm;
            let mut d = (g.first_beat_s - offset).rem_euclid(period);
            if d > period / 2.0 {
                d -= period;
            }
            assert!(
                d.abs() < 0.002,
                "sample {sample}: first beat {}",
                g.first_beat_s
            );
        }
    }

    #[test]
    fn a_drumless_breakdown_does_not_make_the_tempo_drift() {
        // 150 s of a programmed drum stem at 115 BPM with a 40 s breakdown (a pad and a lone
        // cymbal swell): the breakdown's window reads an arbitrary tempo and is skipped
        let a = drum_stem(115.0, 0.012, 150.0, &[(60.0, 100.0)]);
        let g = analyze(&a, SR, 4, false).unwrap();
        assert!((g.bpm - 115.0).abs() < 0.02, "{}", g.bpm);
        assert_eq!(g.drift.verdict, "steady", "{:?}", g.drift);
        assert!(g.drift.spread_bpm < 0.5, "{:?}", g.drift);
        let skipped: Vec<_> = g.drift.windows.iter().filter(|w| !w.used).collect();
        assert!(!skipped.is_empty(), "the breakdown is listed as skipped");
        assert!(
            skipped
                .iter()
                .all(|w| w.skipped.is_some() && w.from_s >= 55.0 && w.to_s <= 105.0)
        );
        assert!(g.drift.windows_used >= 3, "{:?}", g.drift);
    }

    #[test]
    fn sparse_and_silent_sections_of_a_click_track_stay_steady() {
        // 120 s of a 100 BPM click: bars 3-10 of every 12 are silent, so some 30 s windows
        // hold almost nothing
        let period = 0.6;
        let times: Vec<(f64, f32)> = (0..)
            .map(|i| (0.05 + i as f64 * period, i))
            .take_while(|(t, _)| *t < 119.0)
            .filter(|(t, _)| !(15.0..55.0).contains(t) && !(80.0..92.0).contains(t))
            .map(|(t, i)| (t, if i % 4 == 0 { 0.9 } else { 0.5 }))
            .collect();
        let a = vec![clicks(&times, 120.0)];
        let g = analyze(&a, SR, 4, false).unwrap();
        assert!((g.bpm - 100.0).abs() < 0.05, "{}", g.bpm);
        assert_eq!(g.drift.verdict, "steady", "{:?}", g.drift);
        assert!((g.first_beat_s - 0.05).abs() < 0.002, "{}", g.first_beat_s);
        // an all-silent window is listed without a tempo
        let silent = vec![clicks(
            &[
                (0.05, 0.9),
                (0.65, 0.5),
                (1.25, 0.5),
                (1.85, 0.5),
                (2.45, 0.9),
                (3.05, 0.5),
                (3.65, 0.5),
                (4.25, 0.5),
            ],
            100.0,
        )];
        let g = analyze(&silent, SR, 4, false).unwrap();
        // with next to nothing to compare, the verdict says so instead of "steady"
        assert_eq!(g.drift.verdict, "unclear", "{:?}", g.drift);
        assert!(
            g.drift
                .windows
                .iter()
                .any(|w| w.bpm.is_none() && w.skipped == Some("no onsets"))
        );
    }

    #[test]
    fn silence_and_short_audio_have_no_grid() {
        assert!(analyze(&[vec![0.0; 96_000]], SR, 4, false).is_none());
        assert!(analyze(&[vec![0.1; 1000]], SR, 4, false).is_none());
    }
}
