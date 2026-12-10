//! Dairesel menü penceresinin konumu.

/// Ekrandaki bir dikdörtgen (fiziksel piksel).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// Pencereyi imleci ortalayacak şekilde yerleştirir; ekranın kullanılabilir
/// alanından (görev çubuğu hariç) taşarsa içeri kaydırır. Sol üst köşeyi döndürür.
pub fn place(cursor: (i32, i32), size: (u32, u32), work: Rect) -> (i32, i32) {
    let (w, h) = (size.0 as i32, size.1 as i32);
    let clamp = |v: i32, start: i32, len: u32, own: i32| {
        let max = start + len as i32 - own;
        // Pencere alandan büyükse sol/üst kenara yaslanır.
        if max < start { start } else { v.clamp(start, max) }
    };
    (
        clamp(cursor.0 - w / 2, work.x, work.width, w),
        clamp(cursor.1 - h / 2, work.y, work.height, h),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect { x: 0, y: 0, width: 1920, height: 1040 };

    #[test]
    fn centers_on_cursor_when_there_is_room() {
        assert_eq!(place((960, 500), (400, 400), SCREEN), (760, 300));
    }

    #[test]
    fn stays_inside_near_edges() {
        assert_eq!(place((10, 10), (400, 400), SCREEN), (0, 0));
        assert_eq!(place((1915, 1035), (400, 400), SCREEN), (1520, 640));
    }

    #[test]
    fn works_on_a_secondary_monitor_left_of_primary() {
        let left = Rect { x: -1280, y: 100, width: 1280, height: 984 };
        assert_eq!(place((-1270, 120), (400, 400), left), (-1280, 100));
        assert_eq!(place((-640, 600), (400, 400), left), (-840, 400));
    }

    #[test]
    fn oversized_window_pins_to_top_left() {
        let tiny = Rect { x: 0, y: 0, width: 300, height: 300 };
        assert_eq!(place((150, 150), (400, 400), tiny), (0, 0));
    }
}
