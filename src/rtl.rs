//! Text remains in logical UTF-8 order in editors, chat and network payloads.
//! FriBidi is loaded on demand, so a native terminal needs no extra packages.
use libloading::Library;
use std::{env, sync::OnceLock};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

type Log2Vis =
    unsafe extern "C" fn(*const u32, i32, *mut u32, *mut u32, *mut i32, *mut i32, *mut i8) -> i8;
struct Engine {
    _library: Library,
    convert: Log2Vis,
}

fn engine() -> Option<&'static Engine> {
    static LIB: OnceLock<Option<Engine>> = OnceLock::new();
    LIB.get_or_init(|| {
        let names: &[&str] = if cfg!(target_os = "macos") {
            &[
                "/opt/homebrew/lib/libfribidi.0.dylib",
                "/usr/local/lib/libfribidi.0.dylib",
                "libfribidi.0.dylib",
            ]
        } else if cfg!(target_os = "android") {
            &[
                "/data/data/com.termux/files/usr/lib/libfribidi.so",
                "libfribidi.so",
            ]
        } else if cfg!(unix) {
            &["libfribidi.so.0", "libfribidi.so"]
        } else {
            &[]
        };
        names.iter().find_map(|name| {
            // SAFETY: Load the platform's FriBidi C library and retain its handle
            // for the entire lifetime of the ABI-matched function pointer.
            unsafe {
                let lib = Library::new(name).ok()?;
                let convert = *lib.get::<Log2Vis>(b"fribidi_log2vis\0").ok()?;
                Some(Engine {
                    _library: lib,
                    convert,
                })
            }
        })
    })
    .as_ref()
}

#[derive(Clone, Copy, Default)]
pub struct Mode(bool);
impl Mode {
    pub fn parse(name: &str) -> Result<Self, &'static str> {
        let software = match name {
            "software" => true,
            "native" => false,
            "auto" => {
                cfg!(target_os = "android")
                    || env::var_os("TERMUX_VERSION").is_some()
                    || env::var("PREFIX").is_ok_and(|s| s.contains("com.termux"))
            }
            _ => return Err("Use /rtl auto, /rtl software or /rtl native"),
        };
        if software && engine().is_none() {
            return Err("FriBidi unavailable · pkg install fribidi");
        }
        Ok(Self(software))
    }
    pub fn label(self) -> &'static str {
        if self.0 {
            "software"
        } else {
            "native"
        }
    }
    pub fn text(self, s: &str) -> String {
        self.visual(s).map_or_else(|| s.to_owned(), |v| v.text)
    }
    pub fn visual(self, s: &str) -> Option<Visual> {
        if !self.0
            || !s
                .chars()
                .any(|c| matches!(c,'\u{590}'..='\u{8ff}'|'\u{fb1d}'..='\u{fefc}'))
        {
            return None;
        }
        let logical: Vec<u32> = s.chars().map(u32::from).collect();
        let n = logical.len();
        let mut shaped = vec![0u32; n];
        let mut positions = vec![0i32; n];
        let mut levels = vec![0i8; n];
        // FRIBIDI_PAR_ON selects the first strong character.
        let mut base = 0x40;
        // SAFETY: all arrays use the FriBidi element types and contain n
        // entries. The optional visual-to-logical array may be null.
        let result = unsafe {
            (engine()?.convert)(
                logical.as_ptr(),
                n.try_into().ok()?,
                &mut base,
                shaped.as_mut_ptr(),
                positions.as_mut_ptr(),
                std::ptr::null_mut(),
                levels.as_mut_ptr(),
            )
        };
        if result == 0 {
            return None;
        }
        // Reorder whole graphemes. Preserve combining marks, emoji sequences
        // and ZWNJ in logical order inside each cluster.
        let mut glyphs = Vec::new();
        let mut i = 0;
        for (byte, g) in s.grapheme_indices(true) {
            let end = i + g.chars().count();
            let order = *positions[i..end].iter().min()?;
            let cluster: String = positions[i..end]
                .iter()
                .filter_map(|&p| char::from_u32(*shaped.get(p as usize)?))
                .filter(|&c| c != '\u{feff}')
                .collect();
            glyphs.push((order, byte, g.len(), levels[i] & 1 != 0, cluster));
            i = end;
        }
        glyphs.sort_by_key(|g| g.0);
        let mut text = String::new();
        let mut stops = Vec::new();
        let mut x = 0;
        for (_, start, len, rtl, cluster) in glyphs {
            let end = x + cluster.width();
            if start == 0 {
                stops.push((0, if rtl { end } else { x }));
            }
            stops.push((start + len, if rtl { x } else { end }));
            text.push_str(&cluster);
            x = end;
        }
        stops.sort_by_key(|&(_, col)| col);
        Some(Visual {
            text,
            stops,
            rtl: base & 1 != 0,
        })
    }
}
pub struct Visual {
    pub text: String,
    stops: Vec<(usize, usize)>,
    pub rtl: bool,
}
impl Visual {
    pub fn step(&self, byte: usize, right: bool) -> usize {
        let Some(i) = self.stops.iter().position(|&(b, _)| b == byte) else {
            return byte;
        };
        self.stops
            .get(if right { i + 1 } else { i.saturating_sub(1) })
            .map_or(byte, |s| s.0)
    }
    pub fn viewport(&self, byte: usize, width: usize) -> (String, usize) {
        let col = self
            .stops
            .iter()
            .find(|&&(b, _)| b == byte)
            .map_or(0, |s| s.1);
        let pad = if self.rtl {
            width.saturating_sub(self.text.width() + 1)
        } else {
            0
        };
        let mut left = 0;
        let mut start = 0;
        for (i, g) in self.text.grapheme_indices(true) {
            if col.saturating_sub(left) < width {
                break;
            }
            left += g.width();
            start = i + g.len();
        }
        (
            format!("{}{}", " ".repeat(pad), &self.text[start..]),
            (col.saturating_sub(left) + pad).min(width.saturating_sub(1)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_keeps_unicode() {
        let text = "سلام، Termo 123";
        assert_eq!(Mode::parse("native").unwrap().text(text), text);
        assert!(Mode::parse("broken").is_err());
    }
    #[test]
    fn software_shapes_and_tracks_carets() {
        let Ok(mode) = Mode::parse("software") else {
            return;
        };
        let text = "پژوهش";
        let v = mode.visual(text).unwrap();
        assert_eq!(v.text, "\u{feb6}\u{feeb}\u{feed}\u{fb8b}\u{fb58}");
        assert_eq!(v.step(0, false), "پ".len());
        assert_eq!(v.step(text.len(), true), "پژوه".len());
        assert_eq!(v.viewport(text.len(), 10).1, 4);
        assert!(v.viewport(0, 3).1 < 3);
        let mixed = mode.text("سلام دنیا، Termo 123");
        assert!(mixed.contains("Termo 123") && !mixed.contains('\u{feff}'));
        assert!(mode.text("می\u{200c}روم").contains('\u{200c}'));
    }
}
