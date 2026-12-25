//! Native input units, isolated from GPUI's user-selected logical scale.
pub(super) fn normalized(value: f64, min: f64, max: f64) -> Option<f32> {
    if !value.is_finite() || !min.is_finite() || !max.is_finite() || max <= min {
        return None;
    }
    Some(((value - min) / (max - min)).clamp(0., 1.) as f32)
}

#[cfg(any(target_os = "linux", test))]
pub(super) fn physical(logical: f32, combined: f32, percent: u16) -> f32 {
    logical * (combined * 100. / f32::from(percent.max(1)))
}

#[cfg(any(target_os = "linux", test))]
pub(super) fn packed_axis(mask: &[u32], number: u16) -> Option<usize> {
    let word = usize::from(number / 32);
    let flag = 1u32 << (number % 32);
    let bits = *mask.get(word)?;
    if bits & flag == 0 {
        return None;
    }
    Some(
        mask[..word]
            .iter()
            .map(|n| n.count_ones() as usize)
            .sum::<usize>()
            + (bits & (flag - 1)).count_ones() as usize,
    )
}

#[cfg(any(target_os = "linux", test))]
pub(super) fn fixed(whole: i32, frac: u32) -> f64 {
    f64::from(whole) + f64::from(frac) / 4_294_967_296.
}

#[cfg(test)]
mod tests {
    use super::{fixed, normalized, packed_axis, physical};
    #[test]
    fn native_stylus_ranges_include_endpoints_and_ignore_bad_driver_axes() {
        assert_eq!(normalized(0.75, 0., 1.), Some(0.75)); // AppKit
        assert_eq!(normalized(65535., 0., 65535.), Some(1.)); // tablet-v2
        assert_eq!(normalized(4096., 0., 8192.), Some(0.5));
        assert_eq!(normalized(-11., -10., 10.), Some(0.));
        assert_eq!(normalized(7., 7., 7.), None);
        assert_eq!(normalized(f64::NAN, 0., 1.), None);
    }
    #[test]
    fn native_stylus_fixed_point_and_packed_xinput_valuators() {
        assert_eq!(fixed(-2, 1 << 31), -1.5);
        assert_eq!(fixed(23, 1 << 30), 23.25);
        let mask = [0b101, 0x80000002];
        assert_eq!(packed_axis(&mask, 0), Some(0));
        assert_eq!(packed_axis(&mask, 1), None);
        assert_eq!(packed_axis(&mask, 2), Some(1));
        assert_eq!(packed_axis(&mask, 33), Some(2));
        assert_eq!(packed_axis(&mask, 63), Some(3));
        assert_eq!(packed_axis(&mask, 64), None);
    }
    #[test]
    fn native_touch_is_not_scaled_twice_on_hidpi() {
        for dpi in [1., 1.25, 1.5, 2.] {
            for percent in [90u16, 100, 120, 150] {
                let combined = dpi * f32::from(percent) / 100.;
                let device = physical(230.25, combined, percent);
                assert!((device - 230.25 * dpi).abs() < 0.0001);
                assert!((device / combined - 230.25 * 100. / f32::from(percent)).abs() < 0.0001);
            }
        }
    }
}
