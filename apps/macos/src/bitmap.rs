use std::ffi::c_void;

use objc2_core_foundation::{CFRetained, CGFloat, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGContext, CGDataProvider, CGImage,
    CGImageAlphaInfo,
};

pub fn evict_furthest<V>(cache: &mut std::collections::HashMap<(usize, u8), V>, current: usize) {
    if cache.len() >= 12 {
        if let Some(far) = cache
            .keys()
            .max_by_key(|(p, _)| p.abs_diff(current))
            .copied()
        {
            cache.remove(&far);
        }
    }
}

pub fn draw_pdf(
    ctx: &CGContext,
    page: spike_pdf::Rgba,
    premultiplied: bool,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) {
    draw_top_down(
        ctx,
        page.width,
        page.height,
        page.bytes,
        premultiplied,
        x,
        y,
        w,
        h,
    );
}

pub fn draw_top_down(
    ctx: &CGContext,
    width: u32,
    height: u32,
    bytes: Vec<u8>,
    premultiplied: bool,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) {
    let Some(cg) = rgba_image(width, height, bytes, premultiplied) else {
        return;
    };
    draw_retained(ctx, &cg, x, y, w, h);
}

pub fn draw_retained(ctx: &CGContext, cg: &CGImage, x: f64, y: f64, w: f64, h: f64) {
    unsafe {
        CGContext::save_g_state(Some(ctx));
        CGContext::translate_ctm(Some(ctx), x, y + h);
        CGContext::scale_ctm(Some(ctx), 1.0, -1.0);
        CGContext::draw_image(
            Some(ctx),
            CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(w, h)),
            Some(cg),
        );
        CGContext::restore_g_state(Some(ctx));
    }
}

unsafe extern "C-unwind" fn release_bytes(
    info: *mut c_void,
    _data: std::ptr::NonNull<c_void>,
    _size: usize,
) {
    if !info.is_null() {
        drop(Box::from_raw(info as *mut Box<[u8]>));
    }
}

pub fn flip_rows(width: u32, bytes: &[u8]) -> Vec<u8> {
    let stride = width as usize * 4;
    if stride == 0 || bytes.len() % stride != 0 {
        return bytes.to_vec();
    }
    let rows = bytes.len() / stride;
    let mut out = vec![0u8; bytes.len()];
    for row in 0..rows {
        let src = (rows - 1 - row) * stride;
        let dst = row * stride;
        out[dst..dst + stride].copy_from_slice(&bytes[src..src + stride]);
    }
    out
}

pub fn rgba_image(
    width: u32,
    height: u32,
    bytes: Vec<u8>,
    premultiplied: bool,
) -> Option<CFRetained<CGImage>> {
    let expected = width as usize * height as usize * 4;
    if bytes.len() != expected || width == 0 || height == 0 {
        return None;
    }
    let boxed: Box<[u8]> = bytes.into_boxed_slice();
    let ptr = boxed.as_ptr();
    let len = boxed.len();
    let info = Box::into_raw(Box::new(boxed));
    let alpha = if premultiplied {
        CGImageAlphaInfo::PremultipliedLast
    } else {
        CGImageAlphaInfo::Last
    };
    let bitmap = CGBitmapInfo(alpha.0 | CGBitmapInfo::ByteOrder32Big.0);
    unsafe {
        let provider = CGDataProvider::with_data(
            info as *mut c_void,
            ptr as *const c_void,
            len,
            Some(release_bytes),
        )?;
        let space = cached_rgb_space()?;
        CGImage::new(
            width as usize,
            height as usize,
            8,
            32,
            (width * 4) as usize,
            Some(&space),
            bitmap,
            Some(&provider),
            std::ptr::null::<CGFloat>(),
            false,
            CGColorRenderingIntent::RenderingIntentDefault,
        )
    }
}

fn cached_rgb_space() -> Option<CFRetained<CGColorSpace>> {
    thread_local! {
        static SPACE: std::cell::RefCell<Option<CFRetained<CGColorSpace>>> = const { std::cell::RefCell::new(None) };
    }
    SPACE.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            *slot = CGColorSpace::new_device_rgb();
        }
        slot.clone()
    })
}
