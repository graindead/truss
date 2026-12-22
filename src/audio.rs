//! Low-latency multi-stem audio playback for the chart preview.
//!
//! Stems are decoded lazily from the playback position (never the whole song up front),
//! mixed to stereo at the device rate, and handed to the audio callback through a
//! lock-free ring buffer. The number of frames the callback has consumed is the clock
//! that drives the highway, so audio and visuals can't drift apart.

use rtrb::{Consumer, RingBuffer};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*};
use std::sync::{Arc, LazyLock, mpsc};
use std::time::Duration;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::Time;

static CODECS: LazyLock<CodecRegistry> = LazyLock::new(|| {
    let mut reg = CodecRegistry::new();
    symphonia::default::register_enabled_codecs(&mut reg);
    reg.register_audio_decoder::<symphonia_adapter_libopus::OpusDecoder>();
    reg
});

/// One decodable audio file.
struct Stem {
    reader: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    rate: u32,
    channels: usize,
    /// Stereo frames at the *output* rate, ready to mix.
    pending: VecDeque<[f32; 2]>,
    scratch: Vec<f32>,
    resampler: Resampler,
    eof: bool,
    length_secs: f64,
    opus: bool,
}

impl Stem {
    fn open(data: StemData, ext: &str, out_rate: u32) -> Result<Self, String> {
        let mss = MediaSourceStream::new(
            match data {
                StemData::Memory(bytes) => Box::new(std::io::Cursor::new(ArcBytes(bytes))),
                StemData::Sng(slice) => Box::new(slice),
            },
            MediaSourceStreamOptions::default(),
        );
        let mut hint = Hint::new();
        hint.with_extension(ext);
        let reader = symphonia::default::get_probe()
            .probe(&hint, mss, FormatOptions::default(), MetadataOptions::default())
            .map_err(|e| format!("Unsupported audio ({ext}): {e}"))?;
        let track = reader.default_track(TrackType::Audio).ok_or("No audio track")?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .ok_or("No audio codec parameters")?
            .clone();
        let track_id = track.id;
        let rate = params.sample_rate.ok_or("Unknown sample rate")?;
        let channels = params.channels.as_ref().map(|c| c.count()).unwrap_or(2).max(1);
        let length_secs = match (track.num_frames, track.time_base) {
            (Some(n), Some(tb)) => {
                let t = tb.calc_time(symphonia::core::units::Timestamp::new(n as i64));
                t.map(|t| t.as_secs_f64()).unwrap_or(n as f64 / rate as f64)
            }
            (Some(n), None) => n as f64 / rate as f64,
            _ => 0.0,
        };
        let decoder = CODECS
            .make_audio_decoder(&params, &AudioDecoderOptions::default())
            .map_err(|e| format!("No decoder for {ext}: {e}"))?;
        Ok(Self {
            reader,
            decoder,
            track_id,
            rate,
            channels,
            pending: VecDeque::with_capacity(8192),
            scratch: Vec::new(),
            resampler: Resampler::new(rate, out_rate),
            eof: false,
            length_secs,
            opus: params.codec == symphonia::core::codecs::audio::well_known::CODEC_ID_OPUS,
        })
    }

    fn seek(&mut self, secs: f64) {
        self.pending.clear();
        self.resampler.reset();
        self.eof = false;
        let time = Time::try_from_secs_f64(secs.max(0.0)).unwrap_or_default();
        if self
            .reader
            .seek(SeekMode::Accurate, SeekTo::Time { time, track_id: Some(self.track_id) })
            .is_err()
        {
            // Seeking past the end (or unsupported): treat as finished.
            self.eof = secs > 0.0;
        }
        self.decoder.reset();
    }

    /// Decodes one packet into `pending`. Returns false at end of stream.
    fn decode_more(&mut self) -> bool {
        if self.eof {
            return false;
        }
        loop {
            let mut packet = match self.reader.next_packet() {
                Ok(Some(p)) => p,
                Ok(None) | Err(_) => {
                    self.eof = true;
                    return false;
                }
            };
            if packet.track_id != self.track_id {
                continue;
            }
            // Many charts' Opus files have time stamps that fall a little short here and there, and
            // the reader cuts 10 ms out of the song at each to match. Played whole instead.
            if self.opus {
                packet.trim_end = Default::default();
            }
            let Ok(buf) = self.decoder.decode(&packet) else { continue }; // skip corrupt packets
            buf.copy_to_vec_interleaved(&mut self.scratch);
            let ch = self.channels;
            let frames = self.scratch.chunks_exact(ch).map(|f| {
                if ch == 1 { [f[0], f[0]] } else { [f[0], f[1]] }
            });
            self.resampler.process(frames, &mut self.pending);
            return true;
        }
    }
}

/// Streaming resampler (only used when a stem's rate differs from the device): a windowed sinc,
/// so high notes stay clean. Straight lines between samples put a false tone under each of them.
struct Resampler {
    step: f64,
    /// Where the next output sample falls in `past`.
    pos: f64,
    past: Vec<[f32; 2]>,
    /// The filter at each of `PHASES` + 1 places between two samples, `TAPS` values each.
    filter: Vec<f32>,
    bypass: bool,
}

const TAPS: usize = 64;
const PHASES: usize = 256;
/// Samples the filter needs before the one it's at.
const BEFORE: usize = TAPS / 2 - 1;

impl Resampler {
    fn new(from: u32, to: u32) -> Self {
        let bypass = from == to;
        let filter = if bypass { Vec::new() } else { sinc_filter((to as f64 / from as f64).min(1.0) * 0.93) };
        let mut r = Self { step: from as f64 / to as f64, pos: 0.0, past: Vec::new(), filter, bypass };
        r.reset();
        r
    }
    fn reset(&mut self) {
        self.past.clear();
        self.past.resize(BEFORE, [0.0; 2]);
        self.pos = BEFORE as f64;
    }
    fn process(&mut self, input: impl Iterator<Item = [f32; 2]>, out: &mut VecDeque<[f32; 2]>) {
        if self.bypass {
            out.extend(input);
            return;
        }
        self.past.extend(input);
        while self.pos as usize + TAPS / 2 < self.past.len() {
            let at = self.pos as usize;
            let phase = self.pos.fract() * PHASES as f64;
            let (p, t) = (phase as usize, phase.fract() as f32);
            let (near, next) = (&self.filter[p * TAPS..][..TAPS], &self.filter[(p + 1) * TAPS..][..TAPS]);
            let mut sum = [0f32; 2];
            for ((s, a), b) in self.past[at - BEFORE..][..TAPS].iter().zip(near).zip(next) {
                let k = a + (b - a) * t;
                sum[0] += s[0] * k;
                sum[1] += s[1] * k;
            }
            out.push_back(sum);
            self.pos += self.step;
        }
        let done = (self.pos as usize - BEFORE).min(self.past.len());
        self.past.drain(..done);
        self.pos -= done as f64;
    }
}

/// The filter for `Resampler`: passes up to `cutoff` (1 = half the input rate).
fn sinc_filter(cutoff: f64) -> Vec<f32> {
    use std::f64::consts::PI;
    // Kaiser window, about 80 dB down.
    let bessel = |x: f64| (1..30).fold((1.0, 1.0), |(sum, term), k| { let t = term * (x / 2.0 / k as f64).powi(2); (sum + t, t) }).0;
    let mut filter = Vec::with_capacity((PHASES + 1) * TAPS);
    for p in 0..=PHASES {
        let row: Vec<f64> = (0..TAPS)
            .map(|i| {
                let x = i as f64 - BEFORE as f64 - p as f64 / PHASES as f64;
                let sinc = if x.abs() < 1e-9 { 1.0 } else { (PI * x * cutoff).sin() / (PI * x * cutoff) };
                let edge = (x / (TAPS as f64 / 2.0)).clamp(-1.0, 1.0);
                sinc * bessel(8.0 * (1.0 - edge * edge).sqrt())
            })
            .collect();
        let total: f64 = row.iter().sum();
        filter.extend(row.iter().map(|v| (v / total) as f32));
    }
    filter
}

/// Where a stem's (compressed) bytes come from.
pub enum StemData {
    Memory(Arc<[u8]>),
    /// Streamed from a .sng file on disk, unmasked on the fly.
    Sng(crate::sng::MaskedSlice),
}

impl symphonia::core::io::MediaSource for crate::sng::MaskedSlice {
    fn is_seekable(&self) -> bool {
        true
    }
    fn byte_len(&self) -> Option<u64> {
        Some(self.len())
    }
}

struct ArcBytes(Arc<[u8]>);
impl AsRef<[u8]> for ArcBytes {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

/// State shared between the UI, the decoder thread, and the audio callback.
struct Shared {
    rate: u32,
    playing: AtomicBool,
    /// Chart time (ms, f64 bits) at the last seek.
    seek_ms: AtomicU64,
    /// Frames consumed by the callback since the last seek.
    frames: AtomicU64,
    /// Seek generation requested by the decoder / acknowledged (buffer flushed) by the callback.
    generation: AtomicU32,
    acked: AtomicU32,
    volume: AtomicU32,
    /// Seconds of audio heard since the last seek = seconds since `epoch` + this (f64 bits; NaN
    /// while nothing plays).
    clock: AtomicU64,
    epoch: std::time::Instant,
    /// Seconds heard when it was last paused (f64 bits).
    held: AtomicU64,
    /// Decoder has produced everything up to the chart end.
    source_done: AtomicBool,
    ended: AtomicBool,
    /// Playback speed since the last seek (f64 bits; 1 = normal).
    speed: AtomicU64,
}

impl Shared {
    /// Seconds of audio heard since the last seek. Runs on between the device's requests for
    /// more, which can be 40 ms apart: the notes would move in steps otherwise.
    fn heard(&self) -> f64 {
        let held = f64::from_bits(self.held.load(Relaxed));
        let clock = f64::from_bits(self.clock.load(Relaxed));
        if !self.playing.load(Relaxed) || clock.is_nan() {
            return held;
        }
        let sent = self.frames.load(Relaxed) as f64 / self.rate as f64;
        (self.epoch.elapsed().as_secs_f64() + clock).min(sent).max(held)
    }

    /// Back to the start of the buffer, after a seek.
    fn restart(&self) {
        self.frames.store(0, Relaxed);
        self.held.store(0f64.to_bits(), Relaxed);
        self.clock.store(f64::NAN.to_bits(), Relaxed);
    }
}

/// Follows the times a device reports, which jitter and are sometimes seconds off.
#[derive(Default)]
struct Clock {
    at: Option<f64>,
    odd: u32,
}

impl Clock {
    /// The clock after a new reading of it.
    fn follow(&mut self, reading: f64) -> f64 {
        let at = match self.at {
            Some(at) if (reading - at).abs() < 0.15 => {
                self.odd = 0;
                at + (reading - at) * 0.1
            }
            // Far off: believed once it keeps saying so.
            Some(at) if self.odd < 8 => {
                self.odd += 1;
                at
            }
            _ => {
                self.odd = 0;
                reading
            }
        };
        self.at = Some(at);
        at
    }
}

enum Cmd {
    Seek(f64),
    /// A new speed, from this chart time.
    Speed(f64, f64),
    Quit,
}

/// Carries out a seek or speed change; `false` once told to quit.
fn obey(cmd: Cmd, speed: &mut f64, pending_seek: &mut Option<f64>) -> bool {
    match cmd {
        Cmd::Seek(ms) => *pending_seek = Some(ms),
        Cmd::Speed(s, ms) => {
            *speed = s;
            *pending_seek = Some(ms);
        }
        Cmd::Quit => return false,
    }
    true
}

pub struct Player {
    shared: Arc<Shared>,
    cmd: mpsc::Sender<Cmd>,
    end_ms: f64,
}

/// A sample kept to full scale, so audio that goes over it (or several stems adding up to more)
/// is never louder than the volume allows. Broken samples are silent.
fn limit(v: f32) -> f32 {
    if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 }
}

/// A sample as a 16-bit device will play it, dithered: a preview starts quiet enough to use only
/// a hundred or so of the 65,536 steps, and rounding to those alone sounds like crackling.
fn to_16_bit(v: f32, seed: &mut u32) -> f32 {
    let mut noise = || {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 17;
        *seed ^= *seed << 5;
        (*seed >> 8) as f32 / (1u32 << 24) as f32
    };
    let dither = noise() - noise();
    (v * 32767.0 + dither).round().clamp(-32767.0, 32767.0) / 32768.0
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.cmd.send(Cmd::Quit);
    }
}

impl Player {
    /// `stems`: (data, extension). `start_delay_ms`: chart time at which audio time 0 plays.
    /// `fallback_length_ms`: preview length when there is no audio.
    pub fn new(stems: Vec<(StemData, String)>, start_delay_ms: f64, fallback_length_ms: f64) -> Result<Self, String> {
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(Arc<Shared>, f64), String>>();
        let (cmd_tx, cmd_rx) = mpsc::channel::<Cmd>();

        std::thread::Builder::new()
            .name("preview-audio".into())
            .spawn(move || audio_thread(stems, start_delay_ms, fallback_length_ms, cmd_rx, ready_tx))
            .map_err(|e| e.to_string())?;

        let (shared, end_ms) = ready_rx.recv().map_err(|_| "Audio thread failed to start".to_string())??;
        Ok(Self { shared, cmd: cmd_tx, end_ms })
    }

    pub fn end_ms(&self) -> f64 {
        self.end_ms
    }

    pub fn is_playing(&self) -> bool {
        self.shared.playing.load(Relaxed)
    }

    pub fn has_ended(&self) -> bool {
        self.shared.ended.load(Relaxed)
    }

    pub fn play(&self) {
        if self.has_ended() {
            self.seek(0.0);
        }
        self.shared.playing.store(true, Relaxed);
    }

    pub fn pause(&self) {
        self.shared.held.store(self.shared.heard().to_bits(), Relaxed);
        self.shared.playing.store(false, Relaxed);
    }

    pub fn seek(&self, ms: f64) {
        let ms = ms.clamp(0.0, self.end_ms);
        // Publish the target time immediately so the UI doesn't jump back while the buffer refills.
        self.shared.seek_ms.store(ms.to_bits(), Relaxed);
        self.shared.ended.store(false, Relaxed);
        let _ = self.cmd.send(Cmd::Seek(ms));
    }

    /// Plays at this speed (0.5 = half), keeping the pitch: from where it is now.
    pub fn speed(&self) -> f64 {
        f64::from_bits(self.shared.speed.load(Relaxed))
    }

    pub fn set_speed(&self, speed: f64) {
        let ms = self.position_ms();
        self.shared.seek_ms.store(ms.to_bits(), Relaxed);
        let _ = self.cmd.send(Cmd::Speed(speed.clamp(0.25, 1.0), ms));
    }

    /// Volume 0..=1 (perceptual; squared like the original player).
    pub fn set_volume(&self, v: f32) {
        let v = v.clamp(0.0, 1.0);
        self.shared.volume.store((v * v).to_bits(), Relaxed);
    }

    /// Current audible chart position in ms.
    pub fn position_ms(&self) -> f64 {
        let s = &self.shared;
        let seek = f64::from_bits(s.seek_ms.load(Relaxed));
        if s.generation.load(Acquire) != s.acked.load(Acquire) {
            return seek; // seek in flight
        }
        // What's been heard, in chart time (slowed down by the speed: the stretcher's output
        // keeps to the song's timeline, each frame of it `speed` frames of the song).
        let speed = f64::from_bits(s.speed.load(Relaxed));
        (seek + s.heard() * 1000.0 * speed).min(self.end_ms)
    }
}

fn audio_thread(
    stems: Vec<(StemData, String)>,
    start_delay_ms: f64,
    fallback_length_ms: f64,
    cmd_rx: mpsc::Receiver<Cmd>,
    ready: mpsc::Sender<Result<(Arc<Shared>, f64), String>>,
) {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

    let setup = (|| -> Result<_, String> {
        let host = cpal::default_host();
        let device = host.default_output_device().ok_or("No audio output device")?;
        let supported = device.default_output_config().map_err(|e| e.to_string())?;
        #[cfg_attr(not(target_os = "linux"), allow(unused_mut))]
        let mut config = supported.config();
        // PulseAudio buffers about two seconds unless asked not to: more than is decoded ahead
        // here, and a long wait after every seek. 40 ms instead.
        #[cfg(target_os = "linux")]
        if host.id() == cpal::HostId::PulseAudio {
            config.buffer_size = cpal::BufferSize::Fixed(config.sample_rate / 25);
        }
        #[cfg_attr(not(target_os = "linux"), allow(unused_mut))]
        let mut format = supported.sample_format();
        // It converts from this to whatever the card takes. (16 bits is dithered here instead.)
        #[cfg(target_os = "linux")]
        if host.id() == cpal::HostId::PulseAudio && format != cpal::SampleFormat::I16 {
            format = cpal::SampleFormat::F32;
        }
        Ok((device, config, format))
    })();
    let (device, config, sample_format) = match setup {
        Ok(v) => v,
        Err(e) => {
            let _ = ready.send(Err(e));
            return;
        }
    };
    let rate = config.sample_rate;
    let out_channels = config.channels as usize;

    let mut sources: Vec<Stem> = stems
        .into_iter()
        .filter_map(|(data, ext)| Stem::open(data, &ext, rate).ok())
        .collect();
    let audio_len_ms = sources.iter().map(|s| s.length_secs * 1000.0).fold(0.0, f64::max);
    // Same rule as the original player: max(delay + audio, audio, fallback).
    let end_ms = (start_delay_ms + audio_len_ms).max(audio_len_ms).max(fallback_length_ms).max(1.0);

    let shared = Arc::new(Shared {
        rate,
        playing: AtomicBool::new(false),
        seek_ms: AtomicU64::new(0f64.to_bits()),
        frames: AtomicU64::new(0),
        generation: AtomicU32::new(0),
        acked: AtomicU32::new(0),
        volume: AtomicU32::new(0f32.to_bits()),
        clock: AtomicU64::new(f64::NAN.to_bits()),
        epoch: std::time::Instant::now(),
        held: AtomicU64::new(0f64.to_bits()),
        source_done: AtomicBool::new(false),
        ended: AtomicBool::new(false),
        speed: AtomicU64::new(1f64.to_bits()),
    });

    // ~0.5 s of stereo audio buffered ahead.
    let (mut producer, consumer) = RingBuffer::<f32>::new((rate as usize / 2) * 2);

    let stream = match build_stream(&device, &config, sample_format, consumer, shared.clone(), out_channels) {
        Ok(s) => s,
        Err(e) => {
            let _ = ready.send(Err(e));
            return;
        }
    };
    if let Err(e) = stream.play() {
        let _ = ready.send(Err(e.to_string()));
        return;
    }
    let _ = ready.send(Ok((shared.clone(), end_ms)));

    // Decoder loop.
    let mut silence_frames: u64 = 0; // leading silence before audio time 0 (positive start delay)
    let mut frames_until_end: u64 = (end_ms / 1000.0 * rate as f64) as u64;
    let mut pending_seek: Option<f64> = Some(0.0);
    let mut seek_generation = 0u32;
    // Practice speed, and the time-stretcher that keeps its pitch (made the first time the
    // preview is slowed down).
    let mut speed = 1.0f64;
    let mut stretch: Option<wsola::TimeStretch> = None;
    let mut out_buf: Vec<f32> = Vec::new();
    // Song frames given to the stretcher and not yet heard back from it (its own count also
    // holds audio it keeps from the past, so it can't tell how much is waiting).
    let mut waiting = 0f64;

    loop {
        // Commands
        loop {
            let go_on = match cmd_rx.try_recv() {
                Ok(cmd) => obey(cmd, &mut speed, &mut pending_seek),
                Err(mpsc::TryRecvError::Disconnected) => false,
                Err(mpsc::TryRecvError::Empty) => break,
            };
            if !go_on {
                drop(stream);
                return;
            }
        }

        if let Some(ms) = pending_seek.take() {
            // Ask the callback to flush, then wait for it so no stale audio survives.
            seek_generation = seek_generation.wrapping_add(1);
            shared.seek_ms.store(ms.to_bits(), Relaxed);
            shared.source_done.store(false, Relaxed);
            shared.ended.store(false, Relaxed);
            shared.generation.store(seek_generation, Release);
            let deadline = std::time::Instant::now() + Duration::from_millis(250);
            while shared.acked.load(Acquire) != seek_generation && std::time::Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(1));
            }
            if shared.acked.load(Acquire) != seek_generation {
                // Callback isn't running (device stalled); acknowledge ourselves.
                shared.restart();
                shared.acked.store(seek_generation, Release);
            }
            // From here on, at this speed (the stretcher starts afresh from the new spot).
            if speed < 1.0
                && let (Some(r), Some(ch)) = (std::num::NonZeroU32::new(rate), std::num::NonZeroU16::new(2))
            {
                let st = match stretch.take() {
                    Some(st) => st,
                    None => match wsola::TimeStretch::new(r, ch) {
                        Ok(st) => st,
                        Err(_) => {
                            speed = 1.0;
                            shared.speed.store(speed.to_bits(), Relaxed);
                            continue;
                        }
                    },
                };
                let mut st = st;
                st.reset();
                st.set_tempo(speed as f32);
                stretch = Some(st);
            }
            waiting = 0.0;
            shared.speed.store(speed.to_bits(), Relaxed);
            let audio_ms = ms - start_delay_ms;
            silence_frames = if audio_ms < 0.0 { (-audio_ms / 1000.0 * rate as f64) as u64 } else { 0 };
            for s in &mut sources {
                s.seek((audio_ms / 1000.0).max(0.0));
            }
            frames_until_end = (((end_ms - ms) / 1000.0) * rate as f64).max(0.0) as u64;
            continue;
        }

        // Fill the ring buffer.
        let mut wrote = false;
        let slowed = speed < 1.0 && stretch.is_some();
        // Stretched audio waiting to go out first.
        if slowed && let Some(st) = stretch.as_mut() {
            let out = drain(&mut producer, st, &mut out_buf);
            waiting = (waiting - out as f64 * speed).max(0.0);
            wrote |= out > 0;
        }
        // Room left, in frames of the song: when slowed down, as much as the buffer can take
        // once stretched, and nothing while the stretcher already holds ~0.1 s.
        let room = |p: &rtrb::Producer<f32>, waiting: f64| {
            if !slowed {
                p.slots() / 2
            } else if waiting > rate as f64 / 10.0 {
                0
            } else {
                ((p.slots() / 2) as f64 * speed) as usize
            }
        };
        while room(&producer, waiting) >= 1 && frames_until_end > 0 {
            if silence_frames > 0 {
                let n = room(&producer, waiting).min(silence_frames as usize).min(frames_until_end as usize).min(1024);
                waiting += emit(&mut producer, vec![0.0; n * 2], slowed, &mut stretch, &mut out_buf, speed);
                silence_frames -= n as u64;
                frames_until_end -= n as u64;
                wrote = true;
                continue;
            }
            // Make sure each live stem has something to mix.
            for s in sources.iter_mut() {
                while s.pending.is_empty() && s.decode_more() {}
            }
            let available = sources.iter().filter(|s| !s.pending.is_empty()).map(|s| s.pending.len()).min();
            let all_done = sources.iter().all(|s| s.eof && s.pending.is_empty());
            let n = match available {
                Some(a) => a.min(room(&producer, waiting)).min(frames_until_end as usize).min(2048),
                None if all_done => {
                    // Audio finished (or none): pad with silence until the chart end.
                    silence_frames = frames_until_end;
                    continue;
                }
                None => 0,
            };
            if n == 0 {
                break;
            }
            let mut mixed = Vec::with_capacity(n * 2);
            for _ in 0..n {
                let mut l = 0.0;
                let mut r = 0.0;
                for s in sources.iter_mut() {
                    if let Some([a, b]) = s.pending.pop_front() {
                        l += a;
                        r += b;
                    }
                }
                mixed.push(l);
                mixed.push(r);
            }
            waiting += emit(&mut producer, mixed, slowed, &mut stretch, &mut out_buf, speed);
            frames_until_end -= n as u64;
            wrote = true;
        }
        if frames_until_end == 0 {
            shared.source_done.store(true, Relaxed);
        }
        if !wrote {
            let go_on = match cmd_rx.recv_timeout(Duration::from_millis(5)) {
                Ok(cmd) => obey(cmd, &mut speed, &mut pending_seek),
                Err(mpsc::RecvTimeoutError::Disconnected) => false,
                Err(mpsc::RecvTimeoutError::Timeout) => true,
            };
            if !go_on {
                return;
            }
        }
    }
}

/// Hands mixed audio (interleaved stereo) to the callback: as it is at normal speed, else
/// through the stretcher (slower, same pitch). Returns how many song frames are left waiting
/// in the stretcher because of it.
fn emit(producer: &mut rtrb::Producer<f32>, input: Vec<f32>, slowed: bool, stretch: &mut Option<wsola::TimeStretch>, out: &mut Vec<f32>, speed: f64) -> f64 {
    match stretch {
        Some(st) if slowed => {
            st.push(&input);
            let sent = drain(producer, st, out);
            (input.len() / 2) as f64 - sent as f64 * speed
        }
        _ => {
            if let Ok(chunk) = producer.write_chunk_uninit(input.len()) {
                chunk.fill_from_iter(input);
            }
            0.0
        }
    }
}

/// Moves as much stretched audio as fits (in the stretcher's whole steps) to the callback.
/// Returns how many frames went.
fn drain(producer: &mut rtrb::Producer<f32>, st: &mut wsola::TimeStretch, out: &mut Vec<f32>) -> usize {
    let step = st.min_output_buff_size();
    let fit = producer.slots() / step * step;
    if fit == 0 {
        return 0;
    }
    out.resize(fit, 0.0);
    match st.pull(&mut out[..fit]) {
        Ok(n) if n > 0 => {
            if let Ok(chunk) = producer.write_chunk_uninit(n) {
                chunk.fill_from_iter(out[..n].iter().copied());
            }
            n / 2
        }
        _ => 0,
    }
}

fn build_stream(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    format: cpal::SampleFormat,
    mut consumer: Consumer<f32>,
    shared: Arc<Shared>,
    out_channels: usize,
) -> Result<cpal::Stream, String> {
    use cpal::traits::DeviceTrait;
    use cpal::{FromSample, SizedSample};

    fn callback<T: SizedSample + FromSample<f32>>(
        data: &mut [T],
        info: &cpal::OutputCallbackInfo,
        consumer: &mut Consumer<f32>,
        shared: &Shared,
        my_gen: &mut u32,
        clock: &mut Clock,
        dither: &mut Option<u32>,
        out_channels: usize,
    ) {
        let g = shared.generation.load(Acquire);
        if g != *my_gen {
            // Seek: discard everything buffered and restart the clock.
            let n = consumer.slots();
            if let Ok(c) = consumer.read_chunk(n) {
                c.commit_all();
            }
            shared.restart();
            *clock = Clock::default();
            *my_gen = g;
            shared.acked.store(g, Release);
        }

        let frames = data.len() / out_channels;
        if !shared.playing.load(Relaxed) {
            data.fill(T::EQUILIBRIUM);
            *clock = Clock::default();
            shared.clock.store(f64::NAN.to_bits(), Relaxed);
            return;
        }
        // When the first of these frames will be heard.
        let ts = info.timestamp();
        let latency = ts.playback.duration_since(ts.callback).as_secs_f64();
        let sent = shared.frames.load(Relaxed) as f64 / shared.rate as f64;
        // (Now and then a sound server says two seconds for a while; nothing really lags that much.)
        if latency < 0.5 || clock.at.is_none() {
            let reading = sent - latency.min(0.5) - shared.epoch.elapsed().as_secs_f64();
            shared.clock.store(clock.follow(reading).to_bits(), Relaxed);
        }
        let vol = f32::from_bits(shared.volume.load(Relaxed));
        let avail = (consumer.slots() / 2).min(frames);
        if let Ok(chunk) = consumer.read_chunk(avail * 2) {
            let (a, b) = chunk.as_slices();
            let mut it = a.iter().chain(b.iter());
            for frame in data.chunks_exact_mut(out_channels).take(avail) {
                let mut l = limit(*it.next().unwrap_or(&0.0)) * vol;
                let mut r = limit(*it.next().unwrap_or(&0.0)) * vol;
                if let Some(seed) = dither.as_mut().filter(|_| vol > 0.0) {
                    l = to_16_bit(l, seed);
                    r = to_16_bit(r, seed);
                }
                for (c, s) in frame.iter_mut().enumerate() {
                    *s = T::from_sample(match c {
                        0 => l,
                        1 => r,
                        _ => 0.0,
                    });
                }
            }
            chunk.commit_all();
        }
        for s in &mut data[avail * out_channels..] {
            *s = T::EQUILIBRIUM;
        }
        shared.frames.fetch_add(avail as u64, Relaxed);
        if avail < frames && shared.source_done.load(Relaxed) && consumer.slots() == 0 {
            shared.held.store((shared.frames.load(Relaxed) as f64 / shared.rate as f64).to_bits(), Relaxed);
            shared.ended.store(true, Relaxed);
            shared.playing.store(false, Relaxed);
        }
    }

    let err = |e| eprintln!("audio stream error: {e}");
    let mut my_gen = 0u32;
    let mut clock = Clock::default();
    let mut dither = (format == cpal::SampleFormat::I16).then_some(0x9E37_79B9u32);
    macro_rules! build {
        ($t:ty) => {
            device.build_output_stream::<$t, _, _>(
                config.clone(),
                move |data, info| callback(data, info, &mut consumer, &shared, &mut my_gen, &mut clock, &mut dither, out_channels),
                err,
                None,
            )
        };
    }
    let stream = match format {
        cpal::SampleFormat::F32 => build!(f32),
        cpal::SampleFormat::I16 => build!(i16),
        cpal::SampleFormat::U16 => build!(u16),
        cpal::SampleFormat::I32 => build!(i32),
        cpal::SampleFormat::F64 => build!(f64),
        other => return Err(format!("Unsupported output sample format {other:?}")),
    };
    stream.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A high note stays a clean note when its rate is changed, whatever sizes it arrives in.
    #[test]
    fn resampling_is_clean() {
        for (from, to) in [(48000u32, 44100u32), (44100, 48000)] {
            let tone = |i: usize, rate: u32| (i as f64 * 9000.0 * std::f64::consts::TAU / rate as f64).sin() as f32;
            let mut r = Resampler::new(from, to);
            let mut out = VecDeque::new();
            let input: Vec<[f32; 2]> = (0..from as usize).map(|i| [tone(i, from), 0.0]).collect();
            for part in input.chunks(700) {
                r.process(part.iter().copied(), &mut out);
            }
            assert!((out.len() as i64 - to as i64).abs() < 64, "{}", out.len());
            // The first few come in from silence.
            let worst = out.iter().enumerate().skip(100).map(|(i, s)| (s[0] - tone(i, to)).abs()).fold(0.0, f32::max);
            assert!(worst < 0.002, "{from} to {to}: {worst}");
        }
    }

    #[test]
    fn clock_ignores_a_wild_reading() {
        let mut c = Clock::default();
        assert_eq!(c.follow(1.0), 1.0);
        assert!((c.follow(1.02) - 1.002).abs() < 1e-9);
        assert!((c.follow(-0.9) - 1.002).abs() < 1e-9);
        // Unless it goes on.
        for _ in 0..8 {
            c.follow(-0.9);
        }
        assert_eq!(c.follow(-0.9), -0.9);
    }

    /// TRUSS_TEST_SNG=<file.sng>: decode every stem from 3:30 and report speed.
    #[test]
    fn decode_and_seek_speed() {
        let Ok(path) = std::env::var("TRUSS_TEST_SNG") else { return };
        let data = std::fs::read(path).unwrap();
        let sng = crate::sng::read_sng(&data, |n| n.ends_with(".opus") || n.ends_with(".ogg")).unwrap();
        for (name, bytes) in sng.files {
            let ext = name.rsplit('.').next().unwrap().to_string();
            let t = std::time::Instant::now();
            let mut s = Stem::open(StemData::Memory(Arc::from(bytes)), &ext, 48000).unwrap();
            let opened = t.elapsed();
            s.seek(210.0);
            let seeked = t.elapsed();
            let mut frames = 0;
            while frames < 48000 * 10 && s.decode_more() {
                frames += s.pending.len();
                s.pending.clear();
            }
            println!(
                "{name}: len {:.1}s rate {} ch {} | open {:?} seek {:?} decode 10s {:?}",
                s.length_secs, s.rate, s.channels, opened, seeked - opened, t.elapsed() - seeked
            );
            assert!(frames >= 48000 * 9);
        }
    }
}
