// Noise reduction: background noise (typing, fans) taken out of the
// microphone's sound before it is sent (crates/wb-noise), after WebRTC's own
// echo cancellation and in place of its noise suppression. One for the whole app, as the microphone is; it can go
// on and off during a call.

use std::sync::Mutex;
use webrtc_sys::capture_filter;

static FILTER: Mutex<Option<wb_noise::Filter>> = Mutex::new(None);

pub fn reduce(on: bool) {
    // each start is fresh: nothing left of what was heard before
    *FILTER.lock().unwrap_or_else(|e| e.into_inner()) = on.then(Default::default);
    capture_filter::set(on.then_some(filter as capture_filter::Filter));
}

/// On WebRTC's audio thread, every 10 ms.
unsafe extern "C" fn filter(samples: *mut f32, count: usize) {
    // (held elsewhere only for the moment `reduce` takes)
    if let Ok(mut f) = FILTER.try_lock() {
        if let Some(f) = f.as_mut() {
            // SAFETY: webrtc-sys gives `count` samples that are ours for now
            f.process(unsafe { std::slice::from_raw_parts_mut(samples, count) });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::reduce;

    fn loudness(s: &[i16]) -> f64 {
        (s.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / s.len() as f64).sqrt()
    }

    /// Sound through WebRTC's processing as a call sets it up, less the echo
    /// and level parts. How loud its second half comes out.
    fn sent(rate: usize, sound: &[i16], ours: bool) -> f64 {
        reduce(ours);
        // (one or the other, as in a call)
        let mut apm = webrtc_sys::apm::ffi::create_apm(false, false, false, !ours);
        let mut out = vec![0i16; sound.len()];
        let n = rate / 100;
        for (src, dst) in sound.chunks_exact(n).zip(out.chunks_exact_mut(n)) {
            let r = unsafe {
                apm.pin_mut()
                    .process_stream(src.as_ptr(), n, dst.as_mut_ptr(), n, rate as i32, 1)
            };
            assert_eq!(r, 0);
        }
        loudness(&out[sound.len() / 2..])
    }

    /// Four seconds of key presses: short bursts of noise, eight a second,
    /// which WebRTC's own suppression (made for steady noise) lets through.
    fn typing(rate: usize) -> Vec<i16> {
        let mut seed = 1u32;
        let mut soft = 0.0;
        (0..rate * 4)
            .map(|i| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let noise = (seed >> 16) as f32 / 32768.0 - 1.0;
                let since = (i % (rate / 8)) as f32 / rate as f32;
                // a key's knock is duller than plain noise
                soft += 0.4 * (noise - soft) * (48_000.0 / rate as f32).min(2.0);
                (soft * 12_000.0 * (-since / 0.006).exp()) as i16
            })
            .collect()
    }

    /// Four seconds of a fan: a low, steady rush.
    fn fan(rate: usize) -> Vec<i16> {
        let mut seed = 1u32;
        let mut low = 0.0;
        (0..rate * 4)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let noise = (seed >> 16) as f32 / 32768.0 - 1.0;
                low += 0.03 * (48_000.0 / rate as f32) * (noise - low);
                (low * 12_000.0) as i16
            })
            .collect()
    }

    // 16 kHz is what a Bluetooth headset's microphone gives. Typing without
    // the high part of its sound is less clear to the filter: only a fan there.
    #[test]
    fn noise_is_taken_out_of_the_microphones_sound() {
        for (what, rate, sound) in [
            ("typing", 48_000, typing(48_000)),
            ("typing", 32_000, typing(32_000)),
            ("fan", 48_000, fan(48_000)),
            ("fan", 32_000, fan(32_000)),
            ("fan", 16_000, fan(16_000)),
        ] {
            let without = sent(rate, &sound, false);
            let with = sent(rate, &sound, true);
            println!("{what} at {rate}: {without:.0} without, {with:.0} with");
            assert!(without > 50.0, "{what} at {rate}: {without} without it");
            assert!(
                with < without / 3.0,
                "{what} at {rate}: {with} of {without} left"
            );
            assert_eq!(sent(rate, &sound, false), without, "{what}: off again");
        }
    }
}
