//! Procedural sound effects: every `Sfx` is synthesised at startup into a 16-bit mono WAV
//! (noise bursts, pitched blips, thumps) and played through macroquad's audio.

use macroquad::audio::{PlaySoundParams, Sound, load_sound_from_bytes, play_sound};
use sim::event::Sfx;
use std::collections::HashMap;

const RATE: u32 = 44100;

struct Synth {
    seed: u32,
}

impl Synth {
    fn noise(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

/// Parameters of one effect: duration, noise mix, start/end pitch, envelope decay, low-pass.
struct Spec {
    dur: f32,
    noise: f32,
    f0: f32,
    f1: f32,
    decay: f32,
    lp: f32,
    square: bool,
    vol: f32,
}

fn spec(s: Sfx, variant: u8) -> Spec {
    let v = variant as f32;
    match s {
        Sfx::Pistol => Spec { dur: 0.12, noise: 0.7, f0: 900.0, f1: 200.0, decay: 30.0, lp: 0.5, square: true, vol: 0.5 },
        Sfx::Uzi => Spec { dur: 0.08, noise: 0.8, f0: 1100.0, f1: 300.0, decay: 45.0, lp: 0.6, square: true, vol: 0.4 },
        Sfx::Shotgun => Spec { dur: 0.3, noise: 0.95, f0: 300.0, f1: 60.0, decay: 12.0, lp: 0.35, square: false, vol: 0.7 },
        Sfx::Railgun => Spec { dur: 0.45, noise: 0.15, f0: 2400.0, f1: 120.0, decay: 7.0, lp: 0.9, square: false, vol: 0.5 },
        Sfx::Rocket => Spec { dur: 0.5, noise: 0.9, f0: 200.0, f1: 500.0, decay: 5.0, lp: 0.25, square: false, vol: 0.5 },
        Sfx::PlaceBarrel => Spec { dur: 0.15, noise: 0.3, f0: 140.0, f1: 90.0, decay: 20.0, lp: 0.3, square: false, vol: 0.6 },
        Sfx::PlaceMine => Spec { dur: 0.1, noise: 0.1, f0: 1500.0, f1: 1500.0, decay: 25.0, lp: 0.9, square: true, vol: 0.35 },
        Sfx::Arm => Spec { dur: 0.25, noise: 0.0, f0: 1800.0, f1: 2600.0, decay: 6.0, lp: 0.9, square: true, vol: 0.3 },
        Sfx::Explosion => Spec { dur: 1.1, noise: 1.0, f0: 80.0, f1: 30.0, decay: 3.5, lp: 0.12 + v * 0.02, square: false, vol: 0.9 },
        Sfx::HitWall => Spec { dur: 0.07, noise: 0.9, f0: 2000.0 + v * 400.0, f1: 800.0, decay: 60.0, lp: 0.7, square: false, vol: 0.25 },
        Sfx::GrenadeBounce => Spec { dur: 0.08, noise: 0.2, f0: 700.0, f1: 500.0, decay: 40.0, lp: 0.6, square: false, vol: 0.3 },
        Sfx::Pickup => Spec { dur: 0.25, noise: 0.0, f0: 600.0, f1: 1400.0, decay: 8.0, lp: 0.9, square: true, vol: 0.35 },
        Sfx::CreatureHurt => Spec { dur: 0.35, noise: 0.45, f0: 180.0 + v * 30.0, f1: 90.0, decay: 7.0, lp: 0.3, square: true, vol: 0.4 },
        Sfx::HitFloor => Spec { dur: 0.2, noise: 0.6, f0: 90.0, f1: 40.0, decay: 15.0, lp: 0.2, square: false, vol: 0.5 },
        Sfx::PlayerScream => Spec { dur: 0.6, noise: 0.25, f0: 420.0, f1: 160.0, decay: 4.0, lp: 0.5, square: true, vol: 0.45 },
        Sfx::ZombieMoan => Spec { dur: 1.2, noise: 0.2, f0: 110.0 + v * 15.0, f1: 80.0, decay: 2.0, lp: 0.2, square: true, vol: 0.2 },
        Sfx::LevelUp => Spec { dur: 0.6, noise: 0.0, f0: 440.0, f1: 880.0, decay: 3.0, lp: 0.9, square: true, vol: 0.35 },
        Sfx::GameOver => Spec { dur: 1.4, noise: 0.1, f0: 300.0, f1: 70.0, decay: 1.8, lp: 0.6, square: true, vol: 0.45 },
        Sfx::Click => Spec { dur: 0.04, noise: 0.3, f0: 1200.0, f1: 1000.0, decay: 80.0, lp: 0.8, square: true, vol: 0.25 },
        Sfx::Empty => Spec { dur: 0.06, noise: 0.0, f0: 300.0, f1: 250.0, decay: 50.0, lp: 0.8, square: true, vol: 0.25 },
    }
}

fn render(sp: &Spec, seed: u32) -> Vec<u8> {
    let n = (sp.dur * RATE as f32) as usize;
    let mut s = Synth { seed: seed | 1 };
    let mut phase = 0.0f32;
    let mut lp = 0.0f32;
    // Specs are tuned at 22050 Hz; adjust the 1-pole filter coefficient for `RATE`.
    let lp_k = 1.0 - (1.0 - sp.lp).powf(22050.0 / RATE as f32);
    let mut pcm = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f32 / RATE as f32;
        let k = t / sp.dur;
        let f = sp.f0 + (sp.f1 - sp.f0) * k;
        phase += f / RATE as f32;
        let tone = if sp.square { if phase.fract() < 0.5 { 1.0 } else { -1.0 } } else { (phase * std::f32::consts::TAU).sin() };
        let raw = tone * (1.0 - sp.noise) + s.noise() * sp.noise;
        lp += (raw - lp) * lp_k;
        let env = (-sp.decay * t).exp() * (1.0 - (-(t * 400.0)).exp());
        pcm.push((lp * env * sp.vol * 32000.0).clamp(-32767.0, 32767.0) as i16);
    }
    wav(&pcm)
}

fn wav(pcm: &[i16]) -> Vec<u8> {
    let data_len = (pcm.len() * 2) as u32;
    let mut v = Vec::with_capacity(44 + data_len as usize);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(36 + data_len).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&RATE.to_le_bytes());
    v.extend_from_slice(&(RATE * 2).to_le_bytes());
    v.extend_from_slice(&2u16.to_le_bytes());
    v.extend_from_slice(&16u16.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&data_len.to_le_bytes());
    for s in pcm {
        v.extend_from_slice(&s.to_le_bytes());
    }
    v
}

pub const ALL_SFX: [Sfx; 20] = [
    Sfx::Pistol,
    Sfx::Uzi,
    Sfx::Shotgun,
    Sfx::Railgun,
    Sfx::Rocket,
    Sfx::PlaceBarrel,
    Sfx::PlaceMine,
    Sfx::Arm,
    Sfx::Explosion,
    Sfx::HitWall,
    Sfx::GrenadeBounce,
    Sfx::Pickup,
    Sfx::CreatureHurt,
    Sfx::HitFloor,
    Sfx::PlayerScream,
    Sfx::ZombieMoan,
    Sfx::LevelUp,
    Sfx::GameOver,
    Sfx::Click,
    Sfx::Empty,
];

pub struct Audio {
    sounds: HashMap<(Sfx, u8), Sound>,
    pub enabled: bool,
    played_this_frame: u32,
}

impl Audio {
    pub async fn load() -> Audio {
        let mut wavs = Vec::with_capacity(ALL_SFX.len() * 3);
        for (i, &s) in ALL_SFX.iter().enumerate() {
            for v in 0..3u8 {
                let bytes = render(&spec(s, v), 0x9E37_79B9u32.wrapping_mul(i as u32 * 3 + v as u32 + 1));
                wavs.push((s, v, bytes));
            }
        }
        // Poll all decode futures concurrently so wasm32 finishes in a couple of frames
        // instead of 60 sequential frames, with a cap so decode failure never hangs startup.
        let mut pending: Vec<_> = wavs
            .iter()
            .map(|(s, v, bytes)| (*s, *v, Box::pin(load_sound_from_bytes(bytes))))
            .collect();
        let mut sounds = HashMap::with_capacity(pending.len());
        let mut frames = 0u32;
        std::future::poll_fn(|cx| {
            let mut i = 0;
            while i < pending.len() {
                match pending[i].2.as_mut().poll(cx) {
                    std::task::Poll::Ready(res) => {
                        let (s, v, _) = pending.swap_remove(i);
                        if let Ok(snd) = res {
                            sounds.insert((s, v), snd);
                        }
                    }
                    std::task::Poll::Pending => i += 1,
                }
            }
            if pending.is_empty() || frames >= 120 {
                std::task::Poll::Ready(())
            } else {
                frames += 1;
                std::task::Poll::Pending
            }
        })
        .await;
        Audio { sounds, enabled: true, played_this_frame: 0 }
    }

    pub fn begin_frame(&mut self) {
        self.played_this_frame = 0;
    }

    pub fn play(&mut self, s: Sfx, variant: u8, volume: f32) {
        if !self.enabled || self.played_this_frame > 12 {
            return;
        }
        if let Some(snd) = self.sounds.get(&(s, variant % 3)) {
            self.played_this_frame += 1;
            play_sound(snd, PlaySoundParams { looped: false, volume });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_sfx_render_valid_non_silent_wav() {
        for (i, &s) in ALL_SFX.iter().enumerate() {
            for v in 0..3u8 {
                let bytes = render(&spec(s, v), 0x9E37_79B9u32.wrapping_mul(i as u32 * 3 + v as u32 + 1));
                assert!(bytes.len() > 44);
                assert_eq!(&bytes[0..4], b"RIFF");
                assert_eq!(&bytes[8..16], b"WAVEfmt ");
                assert_eq!(u32::from_le_bytes(bytes[24..28].try_into().unwrap()), RATE);
                let data_len = u32::from_le_bytes(bytes[40..44].try_into().unwrap()) as usize;
                assert_eq!(bytes.len(), 44 + data_len);
                let peak = bytes[44..]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|&c| i16::from_le_bytes(c).unsigned_abs())
                    .max()
                    .unwrap_or(0);
                assert!(peak > 500, "{s:?} v{v} peak too quiet: {peak}");
            }
        }
    }
}
