//! The tray icon's three looks, made from the app icon (`icons/32x32.png`):
//! idle (grey), listening (full colour) and dictating (colour with an orange dot, the
//! website's accent: words are being typed).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayLook {
    Idle,
    Listening,
    Dictating,
}

/// The website's accent, `#ff9f0a`.
pub const ACCENT: [u8; 3] = [0xFF, 0x9F, 0x0A];

/// Applies `look` to an RGBA image in place.
pub fn apply(rgba: &mut [u8], width: u32, height: u32, look: TrayLook) {
    match look {
        TrayLook::Listening => {}
        TrayLook::Idle => {
            for px in rgba.as_chunks_mut::<4>().0 {
                let l = (0.299 * f32::from(px[0])
                    + 0.587 * f32::from(px[1])
                    + 0.114 * f32::from(px[2])) as u8;
                px[0] = l;
                px[1] = l;
                px[2] = l;
                px[3] = (f32::from(px[3]) * 0.8) as u8;
            }
        }
        TrayLook::Dictating => {
            let (w, h) = (width as f32, height as f32);
            let r = w.min(h) * 0.22;
            let (cx, cy) = (w - r - 0.5, h - r - 0.5);
            for y in 0..height {
                for x in 0..width {
                    let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
                    let i = ((y * width + x) * 4) as usize;
                    if d <= r {
                        rgba[i..i + 3].copy_from_slice(&ACCENT);
                        rgba[i + 3] = 255;
                    } else if d <= r + 1.5 {
                        // A dark ring so the dot reads on any taskbar colour.
                        rgba[i..i + 3].copy_from_slice(&[0x0B, 0x0D, 0x14]);
                        rgba[i + 3] = 255;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(w: u32, h: u32) -> Vec<u8> {
        (0..w * h).flat_map(|_| [200u8, 50, 100, 255]).collect()
    }

    #[test]
    fn listening_is_the_original() {
        let mut a = image(8, 8);
        apply(&mut a, 8, 8, TrayLook::Listening);
        assert_eq!(a, image(8, 8));
    }

    #[test]
    fn idle_is_grey_and_dimmer() {
        let mut a = image(4, 4);
        apply(&mut a, 4, 4, TrayLook::Idle);
        assert!(a
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| p[0] == p[1] && p[1] == p[2] && p[3] < 255));
    }

    #[test]
    fn dictating_puts_an_orange_dot_bottom_right() {
        let (w, h) = (32, 32);
        let mut a = image(w, h);
        apply(&mut a, w, h, TrayLook::Dictating);
        let px = |x: u32, y: u32| {
            let i = ((y * w + x) * 4) as usize;
            [a[i], a[i + 1], a[i + 2]]
        };
        assert_eq!(px(25, 25), ACCENT);
        assert_eq!(px(2, 2), [200, 50, 100], "top left untouched");
    }
}
