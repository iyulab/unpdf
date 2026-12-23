//! The color a page's color operators set (ISO 32000-1 §8.6), as RGB.

use super::backend::{ImageColorSpace, PdfBackend, ResourceScope, TintSpace};
use super::cmyk::cmyk_to_rgb_unit;
use super::lab::lab_to_rgb_unit;

/// A paint color: RGB in `0..=1`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Rgb(pub f32, pub f32, pub f32);

impl Rgb {
    pub const BLACK: Rgb = Rgb(0.0, 0.0, 0.0);
}

/// The color space colors are set in (`cs`/`CS`, implied by `g`/`rg`/`k`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum PaintSpace {
    Gray,
    Rgb,
    Cmyk,
    Lab {
        white: [f32; 3],
        range: [f32; 4],
    },
    Indexed(ImageColorSpace),
    /// A pattern, with the space an uncolored pattern's color is given in.
    Pattern(Option<Box<PaintSpace>>),
    /// A `Separation` or `DeviceN` space: a tint per colorant its transform maps into an
    /// alternate space.
    Spot(TintSpace),
    /// A space this does not read: its colors are not known.
    Unconverted,
}

impl PaintSpace {
    /// The color `values` stand for, `None` when this cannot convert it.
    pub fn color(&self, values: &[f32]) -> Option<Rgb> {
        let v = |i: usize| values.get(i).copied().unwrap_or(0.0).clamp(0.0, 1.0);
        Some(match self {
            PaintSpace::Gray => Rgb(v(0), v(0), v(0)),
            PaintSpace::Rgb => Rgb(v(0), v(1), v(2)),
            PaintSpace::Cmyk => {
                let [r, g, b] = cmyk_to_rgb_unit(v(0), v(1), v(2), v(3));
                Rgb(r, g, b)
            }
            PaintSpace::Lab { white, range } => {
                let component = |i: usize| values.get(i).copied().unwrap_or(0.0);
                let [r, g, b] =
                    lab_to_rgb_unit(*white, *range, [component(0), component(1), component(2)]);
                Rgb(r, g, b)
            }
            PaintSpace::Indexed(space) => {
                let ImageColorSpace::Indexed {
                    base,
                    hival,
                    lookup,
                } = space
                else {
                    return None;
                };
                let index = (values.first()?.round().max(0.0) as usize).min(*hival as usize);
                let n = base.components();
                let entry = lookup.get(index * n..index * n + n)?;
                PaintSpace::of_image_space(base).color(&base.palette_entry(entry))?
            }
            PaintSpace::Pattern(base) => return base.as_ref()?.color(values),
            PaintSpace::Spot(space) => {
                let tints: Vec<f32> = (0..space.components()).map(v).collect();
                let (alternate, components) = space.alternate_color(&tints)?;
                PaintSpace::of_image_space(alternate).color(&components)?
            }
            PaintSpace::Unconverted => return None,
        })
    }

    /// The color `values` stand for, and whether this converted it. One it cannot is the shade
    /// of its strongest component, 0 white to 1 black; a pattern space without a base this
    /// reads, given no components, keeps `previous`.
    #[cfg(feature = "raster")]
    pub fn resolve(&self, values: &[f32], previous: Rgb) -> (Rgb, bool) {
        if values.is_empty() && matches!(self, PaintSpace::Pattern(None)) {
            return (previous, true);
        }
        match self.color(values) {
            Some(color) => (color, false),
            None => {
                let tint = values
                    .iter()
                    .fold(0.0f32, |tint, &v| tint.max(v.clamp(0.0, 1.0)));
                (Rgb(1.0 - tint, 1.0 - tint, 1.0 - tint), true)
            }
        }
    }

    pub fn of_image_space(space: &ImageColorSpace) -> PaintSpace {
        match space {
            ImageColorSpace::Gray => PaintSpace::Gray,
            ImageColorSpace::Rgb => PaintSpace::Rgb,
            ImageColorSpace::Cmyk => PaintSpace::Cmyk,
            ImageColorSpace::Lab { white, range } => PaintSpace::Lab {
                white: *white,
                range: *range,
            },
            indexed @ ImageColorSpace::Indexed { .. } => PaintSpace::Indexed(indexed.clone()),
            ImageColorSpace::Tint(space) => PaintSpace::Spot(space.clone()),
        }
    }

    /// The samples of a tint transform converting one color in this space reads.
    #[cfg(feature = "raster")]
    pub fn samples_read(&self) -> u64 {
        match self {
            PaintSpace::Spot(space) => space.samples_read(),
            PaintSpace::Indexed(space) => space.pixel_work(),
            PaintSpace::Pattern(Some(base)) => base.samples_read(),
            _ => 0,
        }
    }

    /// The space `name` names for a color operator in `scope`; `admit` is offered the samples of
    /// each function before it is read.
    pub fn named(
        backend: &dyn PdfBackend,
        scope: ResourceScope,
        name: &[u8],
        admit: &mut dyn FnMut(u64) -> bool,
    ) -> PaintSpace {
        if let Some(base) = backend.named_pattern_space_with(scope, name, admit) {
            return PaintSpace::Pattern(base.map(|b| Box::new(PaintSpace::of_image_space(&b))));
        }
        match name {
            b"DeviceGray" | b"G" | b"CalGray" => PaintSpace::Gray,
            b"DeviceRGB" | b"RGB" | b"CalRGB" => PaintSpace::Rgb,
            b"DeviceCMYK" | b"CMYK" => PaintSpace::Cmyk,
            b"Pattern" => PaintSpace::Pattern(None),
            _ => match backend.named_color_space_with(scope, name, admit) {
                Some(space) => PaintSpace::of_image_space(&space),
                None => PaintSpace::Unconverted,
            },
        }
    }

    /// The color setting the space leaves in effect: black, the first palette entry, or full
    /// tint.
    pub fn initial_color(&self) -> Vec<f32> {
        match self {
            PaintSpace::Cmyk => vec![0.0, 0.0, 0.0, 1.0],
            PaintSpace::Gray | PaintSpace::Indexed(_) => vec![0.0],
            PaintSpace::Rgb | PaintSpace::Lab { .. } => vec![0.0, 0.0, 0.0],
            PaintSpace::Spot(space) => vec![1.0; space.components()],
            PaintSpace::Unconverted => vec![1.0],
            PaintSpace::Pattern(_) => Vec::new(),
        }
    }
}
