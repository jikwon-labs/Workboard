// Takes background noise (typing, fans, traffic) out of a microphone's sound
// and leaves the voice: RNNoise, a small neural network made for calls. It
// runs on this computer; no sound is sent anywhere for it.

use nnnoiseless::DenoiseState;

/// Samples in one step: 10 ms at 48,000 a second, the only speed it knows.
pub const FRAME: usize = DenoiseState::FRAME_SIZE;

/// The filter for one microphone. What comes out is 10 ms behind what goes in.
pub struct Filter {
    state: Box<DenoiseState<'static>>,
    out: [f32; FRAME],
}

impl Default for Filter {
    fn default() -> Self {
        Filter {
            state: DenoiseState::new(),
            out: [0.0; FRAME],
        }
    }
}

impl Filter {
    /// Filter the next `FRAME` samples in place. They are as large as 16-bit
    /// samples (-32768..32767), not -1..1.
    pub fn process(&mut self, samples: &mut [f32]) {
        if samples.len() != FRAME {
            return;
        }
        self.state.process_frame(&mut self.out, samples);
        for (s, o) in samples.iter_mut().zip(&self.out) {
            *s = o.clamp(-32768.0, 32767.0);
        }
    }
}

/// What web/noise-worklet.js calls: one filter, and the samples it shares
/// with the page (here -1..1, as browsers have them).
#[cfg(target_arch = "wasm32")]
mod page {
    use super::{Filter, FRAME};

    pub struct Page {
        filter: Filter,
        samples: [f32; FRAME],
    }

    #[no_mangle]
    pub extern "C" fn noise_new() -> *mut Page {
        Box::into_raw(Box::new(Page {
            filter: Filter::default(),
            samples: [0.0; FRAME],
        }))
    }

    /// Where the page puts `FRAME` samples and reads them back.
    ///
    /// # Safety
    /// `page` is from `noise_new`.
    #[no_mangle]
    pub unsafe extern "C" fn noise_samples(page: *mut Page) -> *mut f32 {
        (*page).samples.as_mut_ptr()
    }

    /// # Safety
    /// `page` is from `noise_new`.
    #[no_mangle]
    pub unsafe extern "C" fn noise_process(page: *mut Page) {
        let page = &mut *page;
        for s in &mut page.samples {
            *s *= 32768.0;
        }
        page.filter.process(&mut page.samples);
        for s in &mut page.samples {
            *s /= 32768.0;
        }
    }
}
