use videron_map::ink_color::{Hsv, parse_hex};

#[test]
fn hex_accepts_exactly_six_ascii_digits_and_an_optional_hash() {
    assert_eq!(parse_hex(" #00Fa2C\n"), Some(0x00fa2c));
    assert_eq!(parse_hex("123456"), Some(0x123456));
    assert_eq!(parse_hex("000000"), Some(0));
    assert_eq!(parse_hex("#FFFFFF"), Some(0xffffff));
    for bad in [
        "",
        "#",
        "#abc",
        "##123456",
        "+12345",
        "000000ff",
        "1 2345",
        "# 123456",
        "0x1234",
        "æ1234",
        "１２３４５６",
    ] {
        assert_eq!(parse_hex(bad), None, "{bad:?}");
    }
}

#[test]
fn hue_wheel_has_six_sectors_and_wraps_back_to_red() {
    for (i, rgb) in [0xff0000, 0xffff00, 0x00ff00, 0x00ffff, 0x0000ff, 0xff00ff]
        .into_iter()
        .enumerate()
    {
        let color = Hsv {
            h: i as f32 / 6.,
            s: 1.,
            v: 1.,
        };
        assert_eq!(color.rgb(), rgb);
        assert_eq!(Hsv::from_rgb(rgb), color);
    }
    assert_eq!(
        Hsv {
            h: 1.,
            s: 1.,
            v: 1.
        }
        .rgb(),
        0xff0000
    );
    assert_eq!(
        Hsv {
            h: 0.5,
            s: 0.5,
            v: 0.8
        }
        .rgb(),
        0x66cccc
    );
}

#[test]
fn all_greys_including_black_and_white_have_defined_components() {
    for level in 0..=255 {
        let packed = level * 0x010101;
        let grey = Hsv::from_rgb(packed);
        assert_eq!(
            grey,
            Hsv {
                h: 0.,
                s: 0.,
                v: level as f32 / 255.
            }
        );
        assert_eq!(grey.rgb(), packed);
    }
}

#[test]
fn picking_a_hex_colour_and_confirming_without_edits_preserves_every_byte() {
    for r in (0..=255).step_by(5) {
        for g in (0..=255).step_by(5) {
            for b in (0..=255).step_by(5) {
                let packed = r << 16 | g << 8 | b;
                let color = Hsv::from_rgb(packed);
                for component in [color.h, color.s, color.v] {
                    assert!((0. ..=1.).contains(&component));
                }
                assert_eq!(color.rgb(), packed);
            }
        }
    }
}
