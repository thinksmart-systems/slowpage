//! Two-ink illustrations in a 300 × 240 print area. Book text is typeset separately.
pub(super) fn artwork(family: usize) -> String {
    let mut body = String::new();
    let sun = r##"<circle fill="#ff4d00" cx="212" cy="85" r="76"/>"##;
    match family {
        0 => {
            body.push_str(sun);
            for (x, y, scale) in [(80, 86, 1.), (226, 161, 0.72), (24, 187, 0.42)] {
                body += &format!(
                    r#"<path fill="none" stroke="black" stroke-width="4" d="M128 238 Q125 160 {x} {y}"/><g transform="translate({x} {y}) scale({scale})">"#
                );
                for i in 0..18 {
                    body += &format!(
                        r#"<ellipse cy="-46" ry="48" rx="15" transform="rotate({})"/>"#,
                        i * 20
                    );
                }
                body += "</g>";
            }
        }
        1 => {
            body += r##"<circle cx="100" cy="112" r="89"/><circle cx="200" cy="112" r="89" fill="#eb4d21"/><path fill="#fffbf1" d="M150 38a89 89 0 0 1 0 148 89 89 0 0 1 0-148"/>"##
        }
        4 => {
            for i in 0..9 {
                for j in 0..8 {
                    let radius = (i * j + 4) % 13;
                    if radius == 0 {
                        continue;
                    }
                    body += &format!(
                        r#"<circle cx="{}" cy="{}" r="{}"/>"#,
                        30 + 30 * i,
                        18 + j * 27,
                        radius
                    );
                }
            }
        }
        3 => {
            for i in 0..12 {
                body += &format!(
                    r#"<path fill="none" stroke="black" stroke-width="8" d="M-8 {}l90 -80 75 45 69 -45 85 80"/>"#,
                    90 + 12 * i
                );
            }
        }
        2 => {
            for i in 0..7 {
                let x = i * 45 - 16;
                body += &format!(
                    r##"<path fill="{}" d="M{x} 220v-140l40 -60v140Z"/>"##,
                    if i == 4 { "#ff4d00" } else { "#141413" }
                );
            }
        }
        6 => {
            body += sun;
            for i in 0..19 {
                body += &format!(
                    r#"<path fill="none" stroke="black" stroke-width="6" d="M{} 240 Q120 0 322 {}"/>"#,
                    12 * i - 64,
                    8 * i + 24
                );
            }
        }
        7 => {
            for i in 0..8 {
                body += &format!(
                    r##"<circle cx="{}" cy="120" r="{}" fill="none" stroke="{}" stroke-width="10"/>"##,
                    114 + i * 6,
                    16 + i * 17,
                    if i == 2 { "#ff4d00" } else { "#141413" }
                );
            }
        }
        5 => {
            body += sun;
            for i in 0..10 {
                body += &format!(
                    r#"<path fill="none" stroke="black" stroke-width="7" d="M-5 {}q78 -95 150 -15t170 0"/>"#,
                    96 + i * 12
                );
            }
        }
        // Bauhaus stage: a mobile in suspension.
        8 => {
            body += r##"<path d="M92 -5v90M47 85h214M47 85v96m122 -96v55m92 -55v109" stroke="black" stroke-width="3"/><circle cx="92" cy="48" r="42" fill="#ff4d00"/><circle cx="47" cy="180" r="36"/><circle cx="169" cy="140" r="53"/><circle cx="261" cy="194" r="24" fill="#ff4d00"/>"##;
        }
        // A stair cut out of two overlapping planes.
        9 => {
            body += r##"<circle cx="220" cy="68" r="62" fill="#ff4d00"/><path d="M0 211h37v-30h37v-30h37v-30h37V91h37V61h37V31h37V1h41v40L100 240H0z"/><path fill="#ff4d00" d="M147 245L300 93V245z"/>"##;
        }
        10 => {
            for i in 0..28 {
                body += &format!(
                    r#"<path transform="rotate({} 150 120)" d="M147 83L143 8h14L153 83Z"/>"#,
                    i as f32 * 360. / 28.
                );
            }
            body += r##"<circle cx="150" cy="120" r="30" fill="#ff4d00"/>"##;
        }
        11 => {
            for i in 0..10 {
                let r = 131 - i * 12;
                body += &format!(
                    r#"<path d="M{} 246V138a{r} {r} 0 0 1 {} 0v108" fill="none" stroke="black" stroke-width="6"/>"#,
                    150 - r,
                    r * 2
                );
            }
            body += r##"<circle cx="150" cy="178" r="14" fill="#ff4d00"/>"##;
        }
        12 => {
            for i in 0..4 {
                for j in 0..3 {
                    body += &format!(
                        r##"<g transform="translate({} {}) rotate({})" fill="{}"><path d="M-31 -11h20v-20h22v20h20v22H11v20h-22V11h-20Z"/></g>"##,
                        45 + i * 70,
                        50 + j * 70,
                        (i + j) * 9,
                        if (i, j) == (1, 1) {
                            "#ff4d00"
                        } else {
                            "#141413"
                        }
                    );
                }
            }
        }
        13 => {
            body += r##"<circle cx="110" cy="89" r="75" fill="#ff4d00"/><path d="M0 196L101 61l34 43 48 -77 117 175v38H0z"/>"##;
            for i in 0..8 {
                body += &format!(
                    r##"<path d="M{} 170l47 -78 68 104" fill="none" stroke="#fffbf1" stroke-width="2"/>"##,
                    67 + i * 10
                );
            }
        }
        14 => {
            // Alternating tiles in a warped lattice.
            for i in 0..9 {
                for j in 0..8 {
                    if (i + j) % 2 == 1 {
                        continue;
                    }
                    let y = |x: i32| (j * 34 - 14) as f32 + ((x as f32) * 0.86).sin() * 23.;
                    body += &format!(
                        r##"<path fill="{}" d="M{} {}l34 {}v34l-34 {}Z"/>"##,
                        if i == j + 2 { "#ff4d00" } else { "#141413" },
                        i * 34,
                        y(i),
                        y(i + 1) - y(i),
                        y(i) - y(i + 1)
                    );
                }
            }
        }
        15 => {
            body += r##"<path d="M0 119Q150 -55 300 119Q150 295 0 119Z"/><circle cx="150" cy="119" r="85" fill="#fffbf1"/><circle cx="150" cy="119" r="68" fill="#ff4d00"/><circle cx="150" cy="119" r="34"/><circle cx="170" cy="101" r="11" fill="#fffbf1"/>"##;
        }
        _ => unreachable!(),
    }
    body
}
