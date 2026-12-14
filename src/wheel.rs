use std::f64::consts::{FRAC_PI_2, TAU};

fn color_position(color: [u8; 3]) -> (u32, u32, u32) {
    let [r, g, b] = color.map(i32::from);
    let high = r.max(g).max(b);
    let difference = high - r.min(g).min(b);
    let white_distance = color
        .iter()
        .map(|&value| (255 - u32::from(value)).pow(2))
        .sum();
    if difference == 0 {
        return (0, 0, white_distance);
    }
    let hue = if high == r {
        60_000 * (g - b) / difference
    } else if high == g {
        120_000 + 60_000 * (b - r) / difference
    } else {
        240_000 + 60_000 * (r - g) / difference
    };
    (
        (difference * 65_535 / high) as u32,
        hue.rem_euclid(360_000) as u32,
        white_distance,
    )
}

pub fn arrange(colors: &[[u8; 3]], columns: usize, reverse: bool) -> Vec<[u8; 3]> {
    if colors.is_empty() {
        return Vec::new();
    }
    let columns = columns.clamp(1, colors.len());
    let rows = colors.len().div_ceil(columns);
    let horizontal = columns.saturating_sub(1).max(1) as i64;
    let vertical = rows.saturating_sub(1).max(1) as i64;
    let mut slots: Vec<_> = (0..colors.len())
        .map(|index| {
            let x = 2 * (index % columns) as i64 - columns as i64 + 1;
            let y = 2 * (index / columns) as i64 - rows as i64 + 1;
            let radius = (x.abs() * vertical).max(y.abs() * horizontal);
            let angle = ((y as f64 / vertical as f64).atan2(x as f64 / horizontal as f64)
                + FRAC_PI_2)
                .rem_euclid(TAU);
            let angle = if reverse {
                (-angle).rem_euclid(TAU)
            } else {
                angle
            };
            (radius, angle, index)
        })
        .collect();
    slots.sort_by(|left, right| {
        left.0
            .cmp(&right.0)
            .then_with(|| left.1.total_cmp(&right.1))
            .then_with(|| left.2.cmp(&right.2))
    });
    let mut ordered: Vec<_> = colors
        .iter()
        .copied()
        .map(|color| (color_position(color), color))
        .collect();
    ordered.sort_by_key(|(position, color)| (position.0, position.2, position.1, *color));
    let closest = ordered
        .iter()
        .enumerate()
        .min_by_key(|(_, (position, color))| (position.2, *color))
        .map_or(0, |(index, _)| index);
    let center = ordered.remove(closest);
    ordered.insert(0, center);
    let mut output = vec![[0; 3]; colors.len()];
    let mut start = 0;
    while start < slots.len() {
        let mut end = start + 1;
        while end < slots.len() && slots[end].0 == slots[start].0 {
            end += 1;
        }
        let ring = &mut ordered[start..end];
        ring.sort_by_key(|(position, color)| {
            (u8::from(position.0 == 0), position.1, position.2, *color)
        });
        if ring.len() > 1 {
            let target = slots[start].1;
            let has_hue = ring.iter().any(|(position, _)| position.0 != 0);
            let first = ring
                .iter()
                .enumerate()
                .filter(|(_, (position, _))| !has_hue || position.0 != 0)
                .min_by(|(_, (left, _)), (_, (right, _))| {
                    let distance = |position: &(u32, u32, u32)| {
                        let delta = (f64::from(position.1) / 360_000.0 * TAU - target).abs();
                        delta.min(TAU - delta)
                    };
                    distance(left).total_cmp(&distance(right))
                })
                .map_or(0, |(index, _)| index);
            ring.rotate_left(first);
        }
        for ((_, color), (_, _, index)) in ring.iter().zip(&slots[start..end]) {
            output[*index] = *color;
        }
        start = end;
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_white_in_the_middle_and_uses_each_pixel_once() {
        let colors = [
            [255, 0, 0],
            [255, 128, 0],
            [255, 255, 0],
            [0, 255, 0],
            [0, 255, 255],
            [0, 0, 255],
            [255, 0, 255],
            [255, 0, 128],
            [255, 255, 255],
        ];
        let normal = arrange(&colors, 3, false);
        let reversed = arrange(&colors, 3, true);
        assert_eq!(normal[4], [255, 255, 255]);
        assert_eq!(reversed[4], [255, 255, 255]);
        assert_eq!(normal[1], [255, 0, 0]);
        assert_eq!(normal[5], [255, 255, 0]);
        for y in 0..3 {
            for x in 0..3 {
                assert_eq!(normal[y * 3 + x], reversed[y * 3 + 2 - x]);
            }
        }
        let mut expected = colors.to_vec();
        expected.sort();
        let mut actual = normal;
        actual.sort();
        assert_eq!(actual, expected);
    }

    #[test]
    fn handles_rectangles_incomplete_rows_and_duplicate_colors() {
        let colors: Vec<_> = (0..884)
            .map(|index| [(index % 256) as u8, (index / 256) as u8, 17])
            .chain([[255, 255, 255], [255, 255, 255]])
            .collect();
        for columns in [1, 2, 8, 22, 32, 256] {
            for reverse in [false, true] {
                let mut actual = arrange(&colors, columns, reverse);
                assert_eq!(actual.len(), colors.len());
                let mut expected = colors.clone();
                expected.sort();
                actual.sort();
                assert_eq!(actual, expected);
            }
        }
        assert_eq!(arrange(&[[12, 34, 56]], 1, false), [[12, 34, 56]]);
        assert!(arrange(&[], 1, false).is_empty());
    }
}
