// How good the video is (see crates/wb-voice/src/quality.rs): the app says
// how wide each picture is drawn, and `layer_for` turns that into the layer
// to ask the server for.

/// A simulcast layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoQuality {
    Low,
    Medium,
    High,
}

/// The layer to ask for when a picture is drawn `px` physical pixels wide.
pub fn layer_for(px: f32) -> VideoQuality {
    if px <= 360.0 {
        VideoQuality::Low
    } else if px <= 800.0 {
        VideoQuality::Medium
    } else {
        VideoQuality::High
    }
}
