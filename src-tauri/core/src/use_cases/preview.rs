//! The frame a video would have, for the window and agents.

use crate::domain::{FitMode, ImageStyle};
use crate::infrastructure::thumbnail::generate_image_preview;
use crate::utils::{blocking, predefined_backgrounds, validate_user_path_str};
use crate::Host;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewArgs {
    /// A path, an HTTPS address or a data URL.
    image_path: String,
    width: u32,
    height: u32,
    image_style: Option<ImageStyle>,
    fit_mode: Option<FitMode>,
    background_path: Option<String>,
    background_url: Option<String>,
    background_predefined_id: Option<String>,
}

/// A preview asked by the window or an agent: checked, and drawn off the
/// async threads.
pub async fn preview(args: PreviewArgs, host: &dyn Host) -> Result<String, String> {
    for path in [Some(&args.image_path), args.background_path.as_ref()].into_iter().flatten() {
        if !path.starts_with("data:") && !path.starts_with("https://") {
            validate_user_path_str(path)?;
        }
    }
    let predefined = args.background_predefined_id.as_deref();
    let background = predefined
        .and_then(|id| predefined_backgrounds::resolve(host, id))
        .or(args.background_path)
        .or(args.background_url);
    blocking(move || {
        generate_image_preview(
            &args.image_path,
            background.as_deref(),
            args.image_style.unwrap_or_default(),
            args.fit_mode.unwrap_or_default(),
            args.width,
            args.height,
        )
    })
    .await
}
