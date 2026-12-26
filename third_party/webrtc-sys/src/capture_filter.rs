// Workboard patch: a filter over the microphone's sound (PATCHES.md).

/// Changes 480 samples (10 ms at 48 kHz, mono, as large as 16-bit samples)
/// in place. Called on WebRTC's audio thread, so it mustn't wait or panic.
pub type Filter = unsafe extern "C" fn(samples: *mut f32, count: usize);

extern "C" {
    fn workboard_set_capture_filter(filter: Option<Filter>);
    fn workboard_own_noise_suppression() -> bool;
}

/// Run every microphone's sound through `filter` from now on, or through
/// none, in calls already going too. WebRTC's own noise suppression is off
/// while there is one.
pub fn set(filter: Option<Filter>) {
    // SAFETY: stores the pointer; a fn pointer is good for ever
    unsafe { workboard_set_capture_filter(filter) }
}

/// Whether WebRTC's own noise suppression is on (for tests).
pub fn own_noise_suppression() -> bool {
    // SAFETY: reads a setting
    unsafe { workboard_own_noise_suppression() }
}
