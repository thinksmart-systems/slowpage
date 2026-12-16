/// Keep startup bounded for a new book, but include the saved page in the
/// prefix used for offsets. The file may have been replaced by a shorter one.
pub(crate) fn opening_pages(
    total: usize,
    saved: u32,
    measure: impl FnMut(usize) -> (f32, f32),
) -> (u32, Vec<(f32, f32)>) {
    let page = (saved.max(1) as usize).min(total);
    let count = total.min(page.max(80));
    (page as u32, (0..count).map(measure).collect())
}

pub(crate) fn pdf_index_at(offset: f64, sizes: &[(f32, f32)], display: f64) -> usize {
    let mut y = 0.0;
    for (index, (_, ph)) in sizes.iter().enumerate() {
        let dh = *ph as f64 * display;
        if offset < y + dh {
            return index;
        }
        y += dh + 16.0;
    }
    0
}

pub(crate) fn offset_for_page(sizes: &[(f32, f32)], page: u32, display: f64) -> f64 {
    let index = page.saturating_sub(1) as usize;
    let mut y = 0.0;
    for (i, (_, height)) in sizes.iter().enumerate() {
        if i == index {
            return y;
        }
        y += *height as f64 * display + 16.0;
    }
    0.0
}

// The inter-page gap is in points, so multiplying the old offset would drift.
pub(crate) fn rescale(sizes: &[(f32, f32)], offset: f64, old: f32, new: f32) -> f64 {
    let index = pdf_index_at(offset, sizes, f64::from(old));
    offset_for_page(sizes, index as u32 + 1, f64::from(new))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reopening_beyond_the_initial_prefix_restores_the_saved_page() {
        for (total, saved, expected) in [(300, 137, 137), (300, 81, 81), (97, 137, 97), (300, 0, 1)]
        {
            let (page, sizes) = opening_pages(total, saved, |i| (600., 800. + (i % 3) as f32));
            assert_eq!(page, expected);
            let at = offset_for_page(&sizes, page, 1.);
            assert_eq!(pdf_index_at(at, &sizes, 1.) + 1, expected as usize);
            assert_eq!(
                pdf_index_at(rescale(&sizes, at, 1., 2.), &sizes, 2.) + 1,
                expected as usize
            );
        }
    }

    #[test]
    fn changing_raster_scale_keeps_the_same_fitted_page() {
        let sizes = [(600., 800.), (800., 400.), (595., 842.), (400., 600.)];
        for index in 0..sizes.len() {
            let at = offset_for_page(&sizes, index as u32 + 1, 1.);
            let zoomed = rescale(&sizes, at, 1., 2.);
            assert_eq!(pdf_index_at(zoomed, &sizes, 2.), index);
            assert_eq!(rescale(&sizes, zoomed, 2., 1.), at);
        }
    }
}
