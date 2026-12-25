use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use harfrust::{
    shape, Buffer, Direction, Feature, Font, Language, Script, ShapeOptions, ShaperFont, Tag,
};
use read_fonts::TableProvider;
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Transform};

pub const BOLD_FACE: u8 = 3;
pub const BOLD_ITALIC_FACE: u8 = 4;
pub const CJK_BOLD_FACE: u8 = 5;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct GlyphKey {
    face: u8,
    gid: u32,
    size_q6: u32,
    x_scale_q1000: u16,
    sub_x: u8,
    sub_y: u8,
}

struct GlyphMask {
    left: i32,
    top: i32,
    width: u32,
    height: u32,
    alpha: Box<[u8]>,
}

pub struct Faces {
    latin: OwnedFace,
    italic: OwnedFace,
    bold: Option<OwnedFace>,
    bold_italic: Option<OwnedFace>,
    cjk: OwnedFace,
    cjk_bold: Option<OwnedFace>,
    glyph_cache: Mutex<HashMap<GlyphKey, Option<GlyphMask>>>,
}

struct OwnedFace {
    bytes: &'static [u8],
    index: u32,
    font: Font,
}

#[derive(Clone, Debug)]
pub struct ShapedGlyph {
    pub gid: u32,
    pub advance: f32,
    pub x_offset: f32,
    pub y_offset: f32,
    pub char_index: usize,
}

pub struct ShapeOpts {
    pub italic: bool,
    pub cjk: bool,
    /// The real Bold face. This is not the weight-650 instance of Regular.
    pub bold: bool,
    pub size: f32,
    pub weight: u16,
    pub small_caps: bool,
    pub oldstyle: bool,
}

impl Faces {
    pub fn load_at(
        latin: &str,
        latin_index: u32,
        italic: &str,
        italic_index: u32,
        cjk: &str,
        cjk_index: u32,
    ) -> Result<Self, String> {
        Ok(Self {
            latin: load_face(latin, latin_index)?,
            italic: load_face(italic, italic_index)?,
            bold: None,
            bold_italic: None,
            cjk: load_face(cjk, cjk_index)?,
            cjk_bold: None,
            glyph_cache: Mutex::new(HashMap::new()),
        })
    }

    pub fn load_bold(&mut self, path: &str, index: u32) -> Result<(), String> {
        self.bold = Some(load_face(path, index)?);
        Ok(())
    }

    pub fn load_bold_italic(&mut self, path: &str, index: u32) -> Result<(), String> {
        self.bold_italic = Some(load_face(path, index)?);
        Ok(())
    }

    pub fn load_cjk_bold(&mut self, path: &str, index: u32) -> Result<(), String> {
        self.cjk_bold = Some(load_face(path, index)?);
        Ok(())
    }

    pub fn has_bold(&self) -> bool {
        self.bold.is_some()
    }

    pub fn has_bold_italic(&self) -> bool {
        self.bold_italic.is_some()
    }

    pub fn has_cjk_bold(&self) -> bool {
        self.cjk_bold.is_some()
    }

    /// Resolve the best loaded face slot for the requested script and style.
    pub fn face_for(&self, cjk: bool, italic: bool, bold: bool) -> u8 {
        if cjk {
            if bold && self.cjk_bold.is_some() {
                CJK_BOLD_FACE
            } else {
                2
            }
        } else if bold && italic {
            if self.bold_italic.is_some() {
                BOLD_ITALIC_FACE
            } else if self.bold.is_some() {
                BOLD_FACE
            } else {
                1
            }
        } else if bold {
            if self.bold.is_some() {
                BOLD_FACE
            } else {
                0
            }
        } else if italic {
            1
        } else {
            0
        }
    }

    /// Vertical metrics `(ascent, descent)` in points (both positive) from the
    /// loaded font's `hhea`/`OS/2` tables at `size`.
    pub fn metrics(&self, cjk: bool, size: f32) -> (f32, f32) {
        let owned = if cjk { &self.cjk } else { &self.latin };
        if let Ok(font) = FontRef::from_index(owned.bytes, owned.index) {
            let m = font.metrics(Size::new(size), LocationRef::default());
            if m.ascent.is_finite() && m.descent.is_finite() && m.ascent > 0.0 {
                return (m.ascent, m.descent.abs());
            }
        }
        (size * 0.85, size * 0.25)
    }

    fn owned_face(&self, face: u8) -> &OwnedFace {
        match face {
            1 => &self.italic,
            2 => &self.cjk,
            BOLD_FACE => self.bold.as_ref().unwrap_or(&self.latin),
            BOLD_ITALIC_FACE => self
                .bold_italic
                .as_ref()
                .or(self.bold.as_ref())
                .unwrap_or(&self.italic),
            CJK_BOLD_FACE => self.cjk_bold.as_ref().unwrap_or(&self.cjk),
            _ => &self.latin,
        }
    }

    pub fn shape(&self, text: &str, opts: &ShapeOpts) -> Vec<ShapedGlyph> {
        if text.is_empty() {
            return Vec::new();
        }
        let face = if opts.cjk && opts.bold {
            self.cjk_bold.as_ref().unwrap_or(&self.cjk)
        } else if opts.cjk {
            &self.cjk
        } else if opts.bold && opts.italic {
            self.bold_italic
                .as_ref()
                .or(self.bold.as_ref())
                .unwrap_or(&self.italic)
        } else if opts.bold {
            self.bold.as_ref().unwrap_or(&self.latin)
        } else if opts.italic {
            &self.italic
        } else {
            &self.latin
        };
        let font = if !opts.cjk && !opts.bold && opts.weight >= 650 {
            face.font
                .instance_builder()
                .variations([("wght", 650.0)])
                .build()
        } else {
            face.font.clone()
        };
        let mut shaper = ShaperFont::new(&font);
        let scale = (opts.size * 64.0).round().max(64.0) as i32;
        shaper.set_scale(scale);
        let mut buffer = Buffer::new();
        buffer.push_str(text);
        buffer.set_direction(Direction::LeftToRight);
        buffer.set_script(Some(if opts.cjk { Script::HAN } else { Script::LATIN }));
        let lang = if opts.cjk { b"zh" as &[u8] } else { b"en" };
        if let Some(language) = Language::new(lang) {
            buffer.set_language(Some(language));
        }
        let mut features = Vec::new();
        if opts.small_caps {
            features.push(Feature::new(Tag::new(b"smcp"), 1, ..));
        }
        if opts.oldstyle {
            features.push(Feature::new(Tag::new(b"onum"), 1, ..));
        } else if !opts.cjk {
            features.push(Feature::new(Tag::new(b"lnum"), 1, ..));
        }
        let options = ShapeOptions::new()
            .features(&features)
            .point_size(Some(opts.size));
        if shape(&shaper, &mut buffer, options).is_err() {
            return fallback_glyphs(text, opts.size);
        }
        let infos = buffer.glyph_infos();
        let positions = buffer.glyph_positions();
        let mut glyphs = Vec::with_capacity(infos.len());
        let mut byte_to_char: Vec<(usize, usize)> = Vec::new();
        let mut cur_byte = 0usize;
        let mut cur_char = 0usize;
        let mut chars_iter = text.char_indices();
        for (info, pos) in infos.iter().zip(positions) {
            let cluster = (info.cluster as usize).min(text.len());
            let char_index = if cluster >= cur_byte {
                while cur_byte < cluster {
                    if let Some((b, c)) = chars_iter.next() {
                        byte_to_char.push((b, cur_char));
                        cur_byte = b + c.len_utf8();
                        cur_char += 1;
                    } else {
                        break;
                    }
                }
                if cur_byte == cluster {
                    cur_char
                } else {
                    text.get(..cluster)
                        .map(|prefix| prefix.chars().count())
                        .unwrap_or(0)
                }
            } else {
                match byte_to_char.binary_search_by_key(&cluster, |&(b, _)| b) {
                    Ok(idx) => byte_to_char[idx].1,
                    Err(_) => text
                        .get(..cluster)
                        .map(|prefix| prefix.chars().count())
                        .unwrap_or(0),
                }
            };
            glyphs.push(ShapedGlyph {
                gid: info.glyph_id,
                advance: pos.x_advance as f32 / 64.0,
                x_offset: pos.x_offset as f32 / 64.0,
                y_offset: pos.y_offset as f32 / 64.0,
                char_index,
            });
        }
        if glyphs.is_empty() {
            fallback_glyphs(text, opts.size)
        } else {
            glyphs
        }
    }

    /// Exact uncached vector rasterization for byte-exact golden PNG crops.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_exact(
        &self,
        pixmap: &mut Pixmap,
        face: u8,
        gid: u32,
        x: f32,
        baseline: f32,
        size: f32,
        x_scale: f32,
        color: Color,
    ) {
        if gid == 0 {
            return;
        }
        let x_scale = if x_scale.is_finite() && x_scale > 0.0 {
            x_scale
        } else {
            1.0
        };
        let owned = self.owned_face(face);
        let Ok(font) = FontRef::from_index(owned.bytes, owned.index) else {
            return;
        };
        let Some(outline) = font.outline_glyphs().get(GlyphId::new(gid)) else {
            return;
        };
        let mut pen = Pen {
            path: PathBuilder::new(),
            x,
            baseline,
            x_scale,
        };
        let settings = DrawSettings::unhinted(Size::new(size), LocationRef::default());
        if outline.draw(settings, &mut pen).is_err() {
            return;
        }
        let Some(path) = pen.path.finish() else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        pixmap.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        pixmap: &mut Pixmap,
        face: u8,
        gid: u32,
        x: f32,
        baseline: f32,
        size: f32,
        x_scale: f32,
        color: Color,
    ) {
        if gid == 0 {
            return;
        }
        let x_scale = if x_scale.is_finite() && x_scale > 0.0 {
            x_scale
        } else {
            1.0
        };
        let owned = self.owned_face(face);
        let (mut ox, mut sub_x) = quantize_subpixel(x);
        let (mut oy, mut sub_y) = quantize_subpixel(baseline);
        if sub_x >= 4 {
            ox += 1;
            sub_x = 0;
        }
        if sub_y >= 4 {
            oy += 1;
            sub_y = 0;
        }
        let size_q6 = (size * 64.0).round().max(1.0) as u32;
        let x_scale_q1000 = (x_scale * 1000.0).round().clamp(1.0, u16::MAX as f32) as u16;
        let key = GlyphKey {
            face,
            gid,
            size_q6,
            x_scale_q1000,
            sub_x,
            sub_y,
        };
        if let Ok(mut cache) = self.glyph_cache.lock() {
            if !cache.contains_key(&key) {
                if cache.len() >= 8192 {
                    cache.clear();
                }
                let mask = rasterize_glyph_mask(
                    owned,
                    gid,
                    size_q6 as f32 / 64.0,
                    x_scale_q1000 as f32 / 1000.0,
                    sub_x as f32 * 0.25,
                    sub_y as f32 * 0.25,
                );
                cache.insert(key, mask);
            }
            if let Some(Some(mask)) = cache.get(&key) {
                blit_mask(pixmap, mask, ox, oy, color);
            }
        }
    }
}

fn quantize_subpixel(v: f32) -> (i32, u8) {
    let base = v.floor();
    let frac = ((v - base) * 4.0).round().clamp(0.0, 4.0) as u8;
    (base as i32, frac)
}

fn rasterize_glyph_mask(
    owned: &OwnedFace,
    gid: u32,
    size: f32,
    x_scale: f32,
    sub_x: f32,
    sub_y: f32,
) -> Option<GlyphMask> {
    let font = FontRef::from_index(owned.bytes, owned.index).ok()?;
    let outline = font.outline_glyphs().get(GlyphId::new(gid))?;
    let mut pen = Pen {
        path: PathBuilder::new(),
        x: sub_x,
        baseline: sub_y,
        x_scale,
    };
    let settings = DrawSettings::unhinted(Size::new(size), LocationRef::default());
    outline.draw(settings, &mut pen).ok()?;
    let path = pen.path.finish()?;
    let bounds = path.bounds();
    let min_x = bounds.left().floor() as i32 - 1;
    let min_y = bounds.top().floor() as i32 - 1;
    let max_x = bounds.right().ceil() as i32 + 1;
    let max_y = bounds.bottom().ceil() as i32 + 1;
    let width = (max_x - min_x).max(0) as u32;
    let height = (max_y - min_y).max(0) as u32;
    if width == 0 || height == 0 || width > 2048 || height > 2048 {
        return None;
    }
    let mut tile = Pixmap::new(width, height)?;
    let mut paint = Paint::default();
    paint.set_color(Color::WHITE);
    paint.anti_alias = true;
    tile.fill_path(
        &path,
        &paint,
        FillRule::Winding,
        Transform::from_translate(-min_x as f32, -min_y as f32),
        None,
    );
    let data = tile.data();
    let mut alpha = Vec::with_capacity((width * height) as usize);
    for px in data.as_chunks::<4>().0 {
        alpha.push(px[3]);
    }
    Some(GlyphMask {
        left: min_x,
        top: min_y,
        width,
        height,
        alpha: alpha.into_boxed_slice(),
    })
}

fn blit_mask(pixmap: &mut Pixmap, mask: &GlyphMask, ox: i32, oy: i32, color: Color) {
    let pw = pixmap.width() as i32;
    let ph = pixmap.height() as i32;
    let dst_x0 = ox + mask.left;
    let dst_y0 = oy + mask.top;
    let x_start = (-dst_x0).max(0);
    let y_start = (-dst_y0).max(0);
    let x_end = (mask.width as i32).min(pw - dst_x0);
    let y_end = (mask.height as i32).min(ph - dst_y0);
    if x_start >= x_end || y_start >= y_end {
        return;
    }
    let cr = (color.red() * 255.0).round().clamp(0.0, 255.0) as u32;
    let cg = (color.green() * 255.0).round().clamp(0.0, 255.0) as u32;
    let cb = (color.blue() * 255.0).round().clamp(0.0, 255.0) as u32;
    let ca = (color.alpha() * 255.0).round().clamp(0.0, 255.0) as u32;
    let mw = mask.width as usize;
    let dst_stride = pixmap.width() as usize * 4;
    let dst = pixmap.data_mut();
    for my in y_start..y_end {
        let src_row = (my as usize) * mw;
        let dst_row = ((dst_y0 + my) as usize) * dst_stride;
        for mx in x_start..x_end {
            let cov = mask.alpha[src_row + mx as usize] as u32;
            if cov == 0 {
                continue;
            }
            let sa = (cov * ca + 127) / 255;
            if sa == 0 {
                continue;
            }
            let di = dst_row + ((dst_x0 + mx) as usize) * 4;
            if sa == 255 {
                dst[di] = cr as u8;
                dst[di + 1] = cg as u8;
                dst[di + 2] = cb as u8;
                dst[di + 3] = 255;
            } else {
                let inv = 255 - sa;
                let sr = (cr * sa + 127) / 255;
                let sg = (cg * sa + 127) / 255;
                let sb = (cb * sa + 127) / 255;
                dst[di] = (sr + (dst[di] as u32 * inv + 127) / 255).min(255) as u8;
                dst[di + 1] = (sg + (dst[di + 1] as u32 * inv + 127) / 255).min(255) as u8;
                dst[di + 2] = (sb + (dst[di + 2] as u32 * inv + 127) / 255).min(255) as u8;
                dst[di + 3] = (sa + (dst[di + 3] as u32 * inv + 127) / 255).min(255) as u8;
            }
        }
    }
}

fn fallback_glyphs(text: &str, size: f32) -> Vec<ShapedGlyph> {
    text.chars()
        .enumerate()
        .map(|(char_index, _)| ShapedGlyph {
            gid: 0,
            advance: size * 0.5,
            x_offset: 0.0,
            y_offset: 0.0,
            char_index,
        })
        .collect()
}

struct Pen {
    path: PathBuilder,
    x: f32,
    baseline: f32,
    x_scale: f32,
}

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path
            .move_to(self.x + x * self.x_scale, self.baseline - y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.path
            .line_to(self.x + x * self.x_scale, self.baseline - y);
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.path.quad_to(
            self.x + cx * self.x_scale,
            self.baseline - cy,
            self.x + x * self.x_scale,
            self.baseline - y,
        );
    }
    fn curve_to(&mut self, c1x: f32, c1y: f32, c2x: f32, c2y: f32, x: f32, y: f32) {
        self.path.cubic_to(
            self.x + c1x * self.x_scale,
            self.baseline - c1y,
            self.x + c2x * self.x_scale,
            self.baseline - c2y,
            self.x + x * self.x_scale,
            self.baseline - y,
        );
    }
    fn close(&mut self) {
        self.path.close();
    }
}

fn cached_font_bytes(path: &str) -> Result<&'static [u8], String> {
    static CACHE: OnceLock<Mutex<HashMap<String, &'static [u8]>>> = OnceLock::new();
    let map = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = map.lock() {
        if let Some(&bytes) = guard.get(path) {
            return Ok(bytes);
        }
    }
    let bytes = std::fs::read(path).map_err(|err| format!("{path}: {err}"))?;
    let leaked: &'static [u8] = Box::leak(bytes.into_boxed_slice());
    if let Ok(mut guard) = map.lock() {
        let entry = guard.entry(path.to_string()).or_insert(leaked);
        return Ok(*entry);
    }
    Ok(leaked)
}

fn load_face(path: &str, index: u32) -> Result<OwnedFace, String> {
    let bytes = cached_font_bytes(path)?;
    let font =
        Font::new(bytes, index).ok_or_else(|| format!("font {path} face {index} did not parse"))?;
    Ok(OwnedFace { bytes, index, font })
}

/// Face index and full name for every face in a file. A single font is index 0.
pub fn list_faces(path: &str) -> Result<Vec<(u32, String)>, String> {
    let bytes = cached_font_bytes(path)?;
    let mut faces = Vec::new();
    for index in 0..64 {
        let Ok(font) = FontRef::from_index(bytes, index) else {
            break;
        };
        let name = face_label(&font).unwrap_or_else(|| format!("face {index}"));
        faces.push((index, name));
    }
    if faces.is_empty() {
        return Err(format!("font {path} did not parse"));
    }
    Ok(faces)
}

fn face_label(font: &FontRef) -> Option<String> {
    let table = font.name().ok()?;
    let data = table.string_data();
    let mut fallback = None;
    for record in table.name_record() {
        if record.name_id() != read_fonts::types::NameId::FULL_NAME {
            continue;
        }
        let Ok(string) = record.string(data) else {
            continue;
        };
        let text: String = string.chars().collect();
        if text.is_empty() {
            continue;
        }
        // Font collections can list translated full names before English
        // (e.g. 宋體-簡 標準體). The system face matcher uses English style names.
        if record.platform_id() == 3 && record.language_id() == 0x0409 {
            return Some(text);
        }
        if fallback.is_none() {
            fallback = Some(text);
        }
    }
    fallback
}

pub fn paper() -> Color {
    Color::from_rgba8(
        crate::types::PAPER_RGB.0,
        crate::types::PAPER_RGB.1,
        crate::types::PAPER_RGB.2,
        0xff,
    )
}

pub fn ink() -> Color {
    Color::from_rgba8(
        crate::types::INK_RGB.0,
        crate::types::INK_RGB.1,
        crate::types::INK_RGB.2,
        0xff,
    )
}
