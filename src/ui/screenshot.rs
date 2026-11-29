use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tracing::warn;

const SCREENSHOT_WAIT_FRAMES: u32 = 3;
const SCREENSHOT_DEADLINE_MS: u64 = 5_000;

/// Captures a settled `egui 0.37` frame to PNG using `Context::request_screenshot` and closes.
pub struct ScreenshotCapturer {
    output_path: PathBuf,
    rendered_frame_count: u32,
    requested: bool,
    completed: Arc<AtomicBool>,
    launched_at: Instant,
}

impl ScreenshotCapturer {
    pub fn from_optional_path(optional_path: Option<PathBuf>) -> Option<Self> {
        optional_path.map(|output_path| Self {
            output_path,
            rendered_frame_count: 0,
            requested: false,
            completed: Arc::new(AtomicBool::new(false)),
            launched_at: Instant::now(),
        })
    }

    pub fn advance_and_check_close(&mut self, ctx: &egui::Context) -> bool {
        if self.completed.load(Ordering::SeqCst) {
            return true;
        }
        if self.launched_at.elapsed() >= Duration::from_millis(SCREENSHOT_DEADLINE_MS) {
            warn!("Timed out waiting for egui screenshot callback");
            return true;
        }

        self.rendered_frame_count = self.rendered_frame_count.saturating_add(1);
        if !self.requested && self.rendered_frame_count >= SCREENSHOT_WAIT_FRAMES {
            self.requested = true;
            let output_path = self.output_path.clone();
            let completed_flag = Arc::clone(&self.completed);
            let repaint_ctx = ctx.clone();

            ctx.request_screenshot(move |color_image| {
                if let Err(save_error) = write_color_image_png(&output_path, &color_image) {
                    warn!("Failed saving screenshot PNG: {save_error}");
                }
                completed_flag.store(true, Ordering::SeqCst);
                repaint_ctx.request_repaint();
            });
        }

        ctx.request_repaint();
        false
    }
}

fn write_color_image_png(output_path: &Path, image: &egui::ColorImage) -> Result<(), String> {
    let [width_usize, height_usize] = image.size;
    let width_u32 = u32::try_from(width_usize).map_err(|err| err.to_string())?;
    let height_u32 = u32::try_from(height_usize).map_err(|err| err.to_string())?;
    let file = File::create(output_path).map_err(|err| err.to_string())?;
    let writer = BufWriter::new(file);
    let mut encoder = png::Encoder::new(writer, width_u32, height_u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut png_writer = encoder.write_header().map_err(|err| err.to_string())?;
    png_writer
        .write_image_data(image.as_raw())
        .map_err(|err| err.to_string())
}
