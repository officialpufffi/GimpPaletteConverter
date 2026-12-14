use crate::palette::Palette;
use image::{ImageDecoder, ImageFormat, ImageReader};
use std::{collections::HashMap, path::Path};

pub const MAX_COLORS: usize = 2048;
pub const DEFAULT_COLORS: usize = 256;
const EXACT_LIMIT: usize = 262_144;

pub struct ImageColors {
    pub width: u32,
    pub height: u32,
    pub total_colors: usize,
    samples: Vec<Sample>,
}

#[derive(Clone)]
struct Sample {
    color: [u8; 3],
    count: u64,
    first: usize,
}

struct ColorBox {
    samples: Vec<Sample>,
    population: u64,
    axis: usize,
    spread: u8,
}

impl ColorBox {
    fn new(samples: Vec<Sample>) -> Self {
        let mut low = [255_u8; 3];
        let mut high = [0_u8; 3];
        let mut population = 0;
        for sample in &samples {
            population += sample.count;
            for axis in 0..3 {
                low[axis] = low[axis].min(sample.color[axis]);
                high[axis] = high[axis].max(sample.color[axis]);
            }
        }
        let axis = (0..3).max_by_key(|&axis| high[axis] - low[axis]).unwrap();
        Self {
            samples,
            population,
            axis,
            spread: high[axis] - low[axis],
        }
    }

    fn split(mut self) -> (Self, Self) {
        self.samples
            .sort_unstable_by_key(|sample| (sample.color[self.axis], sample.color));
        let mut population = 0;
        let mut middle = 1;
        for (index, sample) in self.samples.iter().enumerate().take(self.samples.len() - 1) {
            population += sample.count;
            middle = index + 1;
            if population >= self.population.div_ceil(2) {
                break;
            }
        }
        let right = self.samples.split_off(middle);
        (Self::new(self.samples), Self::new(right))
    }

    fn average(&self) -> [u8; 3] {
        let mut sums = [0_u64; 3];
        for sample in &self.samples {
            for (sum, channel) in sums.iter_mut().zip(sample.color) {
                *sum += channel as u64 * sample.count;
            }
        }
        sums.map(|sum| ((sum + self.population / 2) / self.population) as u8)
    }

    fn representative(&self) -> [u8; 3] {
        let average = self.average();
        self.samples
            .iter()
            .min_by_key(|sample| {
                let distance: u32 = sample
                    .color
                    .iter()
                    .zip(average)
                    .map(|(&channel, target)| {
                        let difference = i32::from(channel) - i32::from(target);
                        (difference * difference) as u32
                    })
                    .sum();
                (
                    distance,
                    std::cmp::Reverse(sample.count),
                    sample.first,
                    sample.color,
                )
            })
            .expect("nonempty color group")
            .color
    }
}

fn add_to_bins(bins: &mut [Sample], sample: Sample) {
    let [r, g, b] = sample.color;
    let index =
        ((usize::from(r) >> 2) << 12) | ((usize::from(g) >> 2) << 6) | (usize::from(b) >> 2);
    let bin = &mut bins[index];
    bin.count += sample.count;
    if sample.first < bin.first {
        bin.color = sample.color;
        bin.first = sample.first;
    }
}

impl ImageColors {
    pub fn from_rgba(width: usize, height: usize, pixels: &[u8]) -> Result<Self, String> {
        if width == 0
            || height == 0
            || width > 16_384
            || height > 16_384
            || width
                .checked_mul(height)
                .is_none_or(|count| count > 32_000_000)
        {
            return Err(
                "Images must contain between 1 and 32 million pixels (maximum 16,384 px per side)."
                    .into(),
            );
        }
        if pixels.len() != width * height * 4 {
            return Err("The clipboard image has invalid pixel data.".into());
        }
        Self::from_pixels(
            width as u32,
            height as u32,
            pixels
                .chunks_exact(4)
                .map(|pixel| [pixel[0], pixel[1], pixel[2], pixel[3]]),
        )
    }

    pub fn read(path: &Path) -> Result<Self, String> {
        let mut reader = ImageReader::open(path)
            .map_err(|error| format!("Could not open image: {error}"))?
            .with_guessed_format()
            .map_err(|error| format!("Could not identify image: {error}"))?;
        if !matches!(
            reader.format(),
            Some(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Bmp | ImageFormat::WebP)
        ) {
            return Err("Choose a PNG, JPEG, BMP or WebP image.".into());
        }
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(16_384);
        limits.max_image_height = Some(16_384);
        limits.max_alloc = Some(256 * 1024 * 1024);
        reader.limits(limits);
        let decoder = reader
            .into_decoder()
            .map_err(|error| format!("Could not read image: {error}"))?;
        let (width, height) = decoder.dimensions();
        if width == 0 || height == 0 || u64::from(width) * u64::from(height) > 32_000_000 {
            return Err(
                "Images must contain between 1 and 32 million pixels (maximum 16,384 px per side)."
                    .into(),
            );
        }
        let pixels = image::DynamicImage::from_decoder(decoder)
            .map_err(|error| format!("Could not decode image: {error}"))?
            .into_rgba8();
        Self::from_rgba(width as usize, height as usize, pixels.as_raw())
    }

    fn from_pixels(
        width: u32,
        height: u32,
        pixels: impl IntoIterator<Item = [u8; 4]>,
    ) -> Result<Self, String> {
        let mut bins: Option<Vec<Sample>> = None;
        let mut seen = vec![0_u64; 1 << 18];
        let mut total_colors = 0;
        let mut indices: Option<HashMap<usize, usize>> = Some(HashMap::new());
        let mut samples: Vec<Sample> = Vec::new();
        for (position, [r, g, b, alpha]) in pixels.into_iter().enumerate() {
            if alpha == 0 {
                continue;
            }
            let color = [r, g, b];
            let code = (usize::from(r) << 16) | (usize::from(g) << 8) | usize::from(b);
            let mask = 1_u64 << (code & 63);
            let new_color = seen[code >> 6] & mask == 0;
            if new_color {
                seen[code >> 6] |= mask;
                total_colors += 1;
            }
            if let Some(indices) = &mut indices {
                if !new_color {
                    samples[indices[&code]].count += 1;
                    continue;
                }
                if samples.len() < EXACT_LIMIT {
                    indices.insert(code, samples.len());
                    samples.push(Sample {
                        color,
                        count: 1,
                        first: position,
                    });
                    continue;
                }
            }
            if bins.is_none() {
                let mut entries = vec![
                    Sample {
                        color: [0; 3],
                        count: 0,
                        first: usize::MAX
                    };
                    1 << 18
                ];
                for sample in samples.drain(..) {
                    add_to_bins(&mut entries, sample);
                }
                bins = Some(entries);
                indices = None;
            }
            if let Some(bins) = &mut bins {
                add_to_bins(
                    bins,
                    Sample {
                        color,
                        count: 1,
                        first: position,
                    },
                );
            }
        }
        if let Some(bins) = bins {
            samples = bins.into_iter().filter(|sample| sample.count > 0).collect();
            samples.sort_unstable_by_key(|sample| sample.first);
        }
        if samples.is_empty() {
            return Err(
                "The image has no visible pixels. Fully transparent pixels are ignored.".into(),
            );
        }
        Ok(Self {
            width,
            height,
            total_colors,
            samples,
        })
    }

    pub fn palette(&self, name: &str, maximum: usize) -> Result<Palette, String> {
        if !(1..=MAX_COLORS).contains(&maximum) {
            return Err(format!(
                "Maximum colors must be between 1 and {MAX_COLORS}."
            ));
        }
        let colors: Vec<[u8; 3]> = if self.total_colors <= maximum {
            self.samples.iter().map(|sample| sample.color).collect()
        } else {
            let mut boxes = vec![ColorBox::new(self.samples.clone())];
            while boxes.len() < maximum {
                let Some(index) = boxes
                    .iter()
                    .enumerate()
                    .filter(|(_, group)| group.samples.len() > 1)
                    .max_by_key(|(_, group)| group.population * u64::from(group.spread))
                    .map(|(index, _)| index)
                else {
                    break;
                };
                let (left, right) = boxes.swap_remove(index).split();
                boxes.push(left);
                boxes.push(right);
            }
            boxes.sort_unstable_by_key(|group| {
                group
                    .samples
                    .iter()
                    .map(|sample| sample.first)
                    .min()
                    .unwrap_or(usize::MAX)
            });
            boxes.iter().map(ColorBox::representative).collect()
        };
        Ok(Palette {
            name: name.into(),
            columns: (colors.len() as f64).sqrt().ceil() as usize,
            colors,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_exact_colors_in_first_appearance_order_and_ignores_transparency() {
        let image = ImageColors::from_pixels(
            5,
            1,
            [
                [8, 9, 10, 255],
                [3, 4, 5, 0],
                [8, 9, 10, 255],
                [8, 9, 11, 128],
                [255, 0, 0, 255],
            ],
        )
        .unwrap();
        assert_eq!(
            image.palette("Test", 512).unwrap().colors,
            [[8, 9, 10], [8, 9, 11], [255, 0, 0]]
        );
        assert_eq!(image.total_colors, 3);
        assert!(ImageColors::from_pixels(1, 1, [[1, 2, 3, 0]]).is_err());
        assert!(image.palette("Test", 0).is_err());
        assert!(image.palette("Test", MAX_COLORS + 1).is_err());
    }

    #[test]
    fn honors_all_color_limits_and_uses_pixel_frequency() {
        let image = ImageColors::from_pixels(
            4,
            1,
            [
                [255, 0, 0, 255],
                [255, 0, 0, 255],
                [255, 0, 0, 255],
                [0, 0, 255, 255],
            ],
        )
        .unwrap();
        assert_eq!(image.palette("Test", 1).unwrap().colors, [[255, 0, 0]]);
        let image = ImageColors::from_pixels(
            4096,
            1,
            (0..4096).map(|index| {
                [
                    ((index >> 8) * 17) as u8,
                    (((index >> 4) & 15) * 17) as u8,
                    ((index & 15) * 17) as u8,
                    255,
                ]
            }),
        )
        .unwrap();
        assert_eq!(image.total_colors, 4096);
        for maximum in [1, 2, 16, 256, 512, 2048] {
            let palette = image.palette("Test", maximum).unwrap();
            assert!(!palette.colors.is_empty() && palette.colors.len() <= maximum);
            assert_eq!(
                palette.colors,
                image.palette("Test", maximum).unwrap().colors
            );
        }
    }

    #[test]
    fn keeps_2048_distinct_colors_exact() {
        let pixels: Vec<_> = (0..2048)
            .map(|index| [(index % 256) as u8, (index / 256) as u8, 17, 255])
            .collect();
        let image = ImageColors::from_pixels(2048, 1, pixels.clone()).unwrap();
        let colors = image.palette("Test", 2048).unwrap().colors;
        let expected: Vec<_> = pixels.into_iter().map(|[r, g, b, _]| [r, g, b]).collect();
        assert_eq!(colors, expected);
        assert_eq!(image.total_colors, 2048);
    }

    #[test]
    fn returns_every_requested_color_count_for_884_nearby_colors() {
        let pixels: Vec<_> = (0..884)
            .map(|index| [(index % 256) as u8, (index / 256) as u8, 17, 255])
            .collect();
        let image = ImageColors::from_pixels(884, 1, pixels.clone()).unwrap();
        let original: Vec<_> = pixels.into_iter().map(|[r, g, b, _]| [r, g, b]).collect();
        let source_colors: std::collections::HashSet<_> = original.iter().copied().collect();
        assert_eq!(image.total_colors, 884);
        for maximum in [1, 2, 218, 219, 220, 511, 512, 513, 883, 884, 1024, 2048] {
            let palette = image.palette("Regression", maximum).unwrap();
            assert_eq!(palette.colors.len(), maximum.min(884));
            let unique: std::collections::HashSet<_> = palette.colors.iter().copied().collect();
            assert_eq!(unique.len(), palette.colors.len());
            assert!(
                palette
                    .colors
                    .iter()
                    .all(|color| source_colors.contains(color))
            );
            if maximum >= 884 {
                assert_eq!(palette.colors, original);
            }
        }
    }

    #[test]
    fn large_images_keep_the_requested_count_with_bounded_sampling() {
        let count = 512 * 513;
        let image = ImageColors::from_pixels(
            512,
            513,
            (0..count).map(|index| [index as u8, (index >> 8) as u8, (index >> 16) as u8, 255]),
        )
        .unwrap();
        assert_eq!(image.total_colors, count);
        assert!(image.samples.len() <= EXACT_LIMIT);
        let palette = image.palette("Large", 2048).unwrap();
        assert_eq!(palette.colors.len(), 2048);
        let unique: std::collections::HashSet<_> = palette.colors.iter().copied().collect();
        assert_eq!(unique.len(), 2048);
        assert!(palette.colors.iter().all(|[r, g, b]| (usize::from(*r)
            | (usize::from(*g) << 8)
            | (usize::from(*b) << 16))
            < count));
    }

    #[test]
    fn validates_clipboard_pixels_and_keeps_source_order_after_reduction() {
        let image = ImageColors::from_rgba(2, 1, &[10, 20, 30, 255, 10, 20, 30, 128]).unwrap();
        assert_eq!(image.total_colors, 1);
        assert!(ImageColors::from_rgba(2, 1, &[1, 2, 3, 4]).is_err());
        assert!(ImageColors::from_rgba(0, 0, &[]).is_err());
        assert!(ImageColors::from_rgba(16_385, 1, &[]).is_err());
        assert!(ImageColors::from_rgba(usize::MAX, usize::MAX, &[]).is_err());
        let image =
            ImageColors::from_pixels(3, 1, [[0, 0, 255, 255], [255, 0, 0, 255], [0, 255, 0, 255]])
                .unwrap();
        assert_eq!(image.palette("Order", 2).unwrap().colors[0], [0, 0, 255]);
    }

    #[test]
    fn reads_supported_formats_and_exports_a_readable_gimp_palette() {
        let directory = tempfile::tempdir().unwrap();
        let pixels = image::RgbImage::from_raw(2, 1, vec![255, 0, 0, 0, 255, 0]).unwrap();
        for extension in ["png", "jpg", "bmp", "webp"] {
            let source = directory.path().join(format!("image.{extension}"));
            pixels.save(&source).unwrap();
            let image = ImageColors::read(&source).unwrap();
            assert_eq!((image.width, image.height), (2, 1));
            let palette = image.palette("Test", 512).unwrap();
            let output = directory.path().join("output.gpl");
            palette
                .save_gpl(&output, palette.max_columns().min(2))
                .unwrap();
            assert_eq!(Palette::read(&output).unwrap().colors, palette.colors);
        }
        let invalid = directory.path().join("invalid.png");
        std::fs::write(&invalid, "invalid").unwrap();
        assert!(ImageColors::read(&invalid).is_err());
    }
}
