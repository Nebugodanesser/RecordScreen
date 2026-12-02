/// Logical rectangle in the compositor's global coordinate space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Crop {
    pub left: i32,
    pub right: i32,
    pub top: i32,
    pub bottom: i32,
}

impl Crop {
    pub const NONE: Crop = Crop {
        left: 0,
        right: 0,
        top: 0,
        bottom: 0,
    };
}

/// Format elapsed seconds as `MM:SS`, or `H:MM:SS` for recordings longer than
/// an hour. The tray label and the floating indicator use exactly this format.
pub fn format_elapsed(total_seconds: u64) -> String {
    let hours = total_seconds / 3600;
    let minutes = (total_seconds % 3600) / 60;
    let seconds = total_seconds % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

/// Convert a global logical selection into videocrop values for a stream whose
/// logical position/size is known. The pipeline first scales the captured
/// stream to the portal's logical size, so no HiDPI factor is needed here.
/// Crop edges are rounded to even pixels because the output is I420.
pub fn crop_for_selection(
    selection: Rect,
    stream_position: (i32, i32),
    stream_size: (u32, u32),
) -> Option<Crop> {
    let width = i32::try_from(stream_size.0).ok()?;
    let height = i32::try_from(stream_size.1).ok()?;
    if width < 2 || height < 2 {
        return None;
    }

    let left = (selection.x - stream_position.0).clamp(0, width);
    let top = (selection.y - stream_position.1).clamp(0, height);
    let right = (selection.x + selection.width - stream_position.0).clamp(0, width);
    let bottom = (selection.y + selection.height - stream_position.1).clamp(0, height);

    // Snap to even coordinates so the H.264 encoder receives I420 frames with
    // even dimensions.
    let left = left & !1;
    let top = top & !1;
    let mut crop_width = (right - left).max(0) & !1;
    let mut crop_height = (bottom - top).max(0) & !1;
    if crop_width < 2 || crop_height < 2 {
        return None;
    }
    crop_width = crop_width.min((width - left) & !1);
    crop_height = crop_height.min((height - top) & !1);
    if crop_width < 2 || crop_height < 2 {
        return None;
    }

    let right = width - left - crop_width;
    let bottom = height - top - crop_height;
    if right < 0 || bottom < 0 {
        return None;
    }

    Some(Crop {
        left,
        right,
        top,
        bottom,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elapsed_formats_minutes_and_hours() {
        assert_eq!(format_elapsed(0), "00:00");
        assert_eq!(format_elapsed(9), "00:09");
        assert_eq!(format_elapsed(61), "01:01");
        assert_eq!(format_elapsed(3599), "59:59");
        assert_eq!(format_elapsed(3661), "1:01:01");
    }

    #[test]
    fn fullscreen_has_no_crop() {
        let crop = crop_for_selection(
            Rect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            },
            (0, 0),
            (1920, 1080),
        )
        .unwrap();
        assert_eq!(crop, Crop::NONE);
    }

    #[test]
    fn area_crop_uses_stream_coordinates() {
        let crop = crop_for_selection(
            Rect {
                x: 1100,
                y: 150,
                width: 400,
                height: 300,
            },
            (100, 50),
            (1920, 1080),
        )
        .unwrap();
        assert_eq!(crop.left, 1000);
        assert_eq!(crop.top, 100);
        assert_eq!(crop.right, 520);
        assert_eq!(crop.bottom, 680);
    }

    #[test]
    fn crop_is_clamped_and_even() {
        let crop = crop_for_selection(
            Rect {
                x: -10,
                y: -11,
                width: 300,
                height: 301,
            },
            (0, 0),
            (1920, 1080),
        )
        .unwrap();
        assert_eq!(crop.left, 0);
        assert_eq!(crop.top, 0);
        assert_eq!(crop.right, 1630);
        assert_eq!(crop.bottom, 790);
    }
}
