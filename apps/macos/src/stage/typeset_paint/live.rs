//! The Rust compositor owns glyph IDs and positions. During a size transition,
//! send whole runs to Core Text instead of rebuilding two Retina page bitmaps.
use super::*;
use crate::typeset_page::{Ink, PageFrame, Session};
use objc2_core_foundation::{CFRetained, CGAffineTransform, CFURL};
use objc2_core_text::{CTFont, CTFontDescriptor, CTFontManagerCreateFontDescriptorsFromURL};
use std::ptr::NonNull;

type Fonts = HashMap<(String, u32), CFRetained<CTFontDescriptor>>;
thread_local! {
    static FACES: RefCell<Fonts> = RefCell::new(Fonts::new());
}

fn descriptor((path, index): (&str, u32)) -> Option<CFRetained<CTFontDescriptor>> {
    FACES.with_borrow_mut(|faces| {
        let key = (path.to_owned(), index);
        if let Some(face) = faces.get(&key) {
            return Some(face.clone());
        }
        let url = CFURL::from_file_path(path)?;
        // Core Text returns an array of font descriptors. Retain the selected
        // face before dropping the array, including nonzero collection indices.
        let all = unsafe { CTFontManagerCreateFontDescriptorsFromURL(&url)? };
        if index as usize >= all.len() {
            return None;
        }
        let face = unsafe {
            let raw = all
                .value_at_index(index as isize)
                .cast::<CTFontDescriptor>();
            CFRetained::retain(NonNull::new(raw.cast_mut())?)
        };
        faces.insert(key, face.clone());
        Some(face)
    })
}

pub(super) fn paint(
    ctx: &CGContext,
    frame: PageFrame,
    scale: f64,
    session: &Session,
    ink: &[Ink],
) -> bool {
    let mut faces = HashMap::new();
    for item in ink {
        let id = item.g.font.0;
        if let std::collections::hash_map::Entry::Vacant(e) = faces.entry(id) {
            let Some(face) = session.face(id).and_then(descriptor) else {
                return false;
            };
            e.insert(face);
        }
    }
    let c = Some(ctx);
    let old_matrix = CGContext::text_matrix(c);
    let identity = CGAffineTransform {
        a: 1.,
        b: 0.,
        c: 0.,
        d: 1.,
        tx: 0.,
        ty: 0.,
    };
    CGContext::save_g_state(c);
    CGContext::set_text_matrix(c, identity);
    CGContext::clip_to_rect(
        c,
        NSRect::new(
            NSPoint::new(frame.x, frame.y),
            NSSize::new(frame.w, frame.h),
        ),
    );
    CGContext::translate_ctm(c, frame.x + frame.w / 2., frame.y);
    // Match the fitted raster even while live resize defers composition.
    CGContext::scale_ctm(c, scale, -scale);
    let (r, g, b) = superreader_typeset::INK_RGB;
    CGContext::set_rgb_fill_color(
        c,
        f64::from(r) / 255.,
        f64::from(g) / 255.,
        f64::from(b) / 255.,
        1.,
    );
    let opacity = crate::shelf_pass::body_alpha();
    let mut fonts = HashMap::new();
    let mut glyphs = Vec::new();
    let mut points = Vec::new();
    for run in ink.chunk_by(|a, b| {
        a.g.font == b.g.font
            && a.g.size == b.g.size
            && a.g.x_scale == b.g.x_scale
            && a.alpha == b.alpha
    }) {
        glyphs.clear();
        points.clear();
        for i in run {
            glyphs.push(i.g.glyph_id as u16);
            points.push(NSPoint::new(i.g.ink_x().into(), -f64::from(i.g.baseline_y)));
        }
        let first = &run[0];
        CGContext::set_alpha(c, opacity * f64::from(first.alpha));
        let matrix = CGAffineTransform {
            a: first.g.x_scale.into(),
            ..identity
        };
        // Both arrays contain exactly one entry per glyph in the nonempty run.
        unsafe {
            let key = (
                first.g.font.0,
                first.g.size.to_bits(),
                first.g.x_scale.to_bits(),
            );
            let font = fonts.entry(key).or_insert_with(|| {
                CTFont::with_font_descriptor(&faces[&first.g.font.0], first.g.size.into(), &matrix)
            });
            font.draw_glyphs(
                NonNull::from(glyphs.as_mut_slice()).cast(),
                NonNull::from(points.as_mut_slice()).cast(),
                run.len(),
                ctx,
            );
        }
    }
    CGContext::restore_g_state(c);
    CGContext::set_text_matrix(c, old_matrix);
    true
}
