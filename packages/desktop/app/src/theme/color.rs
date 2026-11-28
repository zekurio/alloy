//! CSS color parsing and the contrast and mixing math the web app's theme
//! engine uses (`packages/ui/src/lib/color.ts` and `theme-color-math.ts`).
//! Channels are 0–255 floats like the web code, so derived colors round the
//! same way.

use gpui_kit::{Hsla, Rgba as GpuiRgba};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

pub const BLACK: Rgba = Rgba::opaque(0., 0., 0.);
pub const WHITE: Rgba = Rgba::opaque(255., 255., 255.);
const SOFT_BLACK: Rgba = Rgba::opaque(16., 14., 18.);
const SOFT_WHITE: Rgba = Rgba::opaque(250., 248., 252.);

impl Rgba {
    pub const fn opaque(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b, a: 1. }
    }

    pub fn with_alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }

    pub fn hsla(self) -> Hsla {
        GpuiRgba {
            r: self.r / 255.,
            g: self.g / 255.,
            b: self.b / 255.,
            a: self.a,
        }
        .into()
    }

    /// Opaque `#rrggbb`.
    pub fn hex(self) -> String {
        format!(
            "#{:02x}{:02x}{:02x}",
            self.r.round().clamp(0., 255.) as u8,
            self.g.round().clamp(0., 255.) as u8,
            self.b.round().clamp(0., 255.) as u8
        )
    }

    /// `#rrggbbaa` when translucent, for gpui-component's theme config.
    pub fn hex_alpha(self) -> String {
        if self.a >= 1. {
            return self.hex();
        }
        format!(
            "{}{:02x}",
            self.hex(),
            (self.a * 255.).round().clamp(0., 255.) as u8
        )
    }
}

/// Parses `#rgb[a]`, `#rrggbb[aa]`, `rgb()`/`rgba()`, `oklch()`, and the
/// `transparent`, `white`, and `black` keywords: every form the bundled and
/// custom themes use.
pub fn parse(value: &str) -> Option<Rgba> {
    let input = value.trim().to_ascii_lowercase();
    match input.as_str() {
        "transparent" => return Some(BLACK.with_alpha(0.)),
        "white" => return Some(WHITE),
        "black" => return Some(BLACK),
        _ => {}
    }
    if let Some(hex) = input.strip_prefix('#') {
        return parse_hex(hex);
    }
    let (name, args) = input.split_once('(')?;
    let args = args.strip_suffix(')')?;
    let (channels, alpha) = match args.split_once('/') {
        Some((channels, alpha)) => (channels, Some(alpha.trim())),
        None => (args, None),
    };
    let parts: Vec<&str> = channels
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|part| !part.is_empty())
        .collect();
    match name.trim() {
        "rgb" | "rgba" => {
            let (rgb, alpha) = match (parts.len(), alpha) {
                (3, alpha) => (&parts[..], alpha),
                (4, None) => (&parts[..3], Some(parts[3])),
                _ => return None,
            };
            let channel = |part: &str| -> Option<f32> {
                Some(match part.strip_suffix('%') {
                    Some(percent) => percent.parse::<f32>().ok()? * 2.55,
                    None => part.parse::<f32>().ok()?,
                })
            };
            Some(Rgba {
                r: channel(rgb[0])?,
                g: channel(rgb[1])?,
                b: channel(rgb[2])?,
                a: alpha.map_or(Some(1.), parse_alpha)?,
            })
        }
        "oklch" => {
            if parts.len() != 3 {
                return None;
            }
            let lightness = match parts[0].strip_suffix('%') {
                Some(percent) => percent.parse::<f32>().ok()? / 100.,
                None => parts[0].parse::<f32>().ok()?,
            };
            let chroma = parts[1].parse::<f32>().ok()?;
            let hue = parts[2].trim_end_matches("deg").parse::<f32>().ok()?;
            let (sin, cos) = hue.to_radians().sin_cos();
            let mut color = oklab_to_rgb(Oklab {
                l: lightness,
                a: chroma * cos,
                b: chroma * sin,
            });
            color.a = alpha.map_or(Some(1.), parse_alpha)?;
            Some(color)
        }
        _ => None,
    }
}

fn parse_alpha(value: &str) -> Option<f32> {
    match value.strip_suffix('%') {
        Some(percent) => percent.parse::<f32>().ok().map(|p| p / 100.),
        None => value.parse::<f32>().ok(),
    }
}

fn parse_hex(digits: &str) -> Option<Rgba> {
    let expand = |part: &str| -> Option<f32> {
        let value = u8::from_str_radix(part, 16).ok()?;
        Some(if part.len() == 1 {
            (value * 17) as f32
        } else {
            value as f32
        })
    };
    let (step, count) = match digits.len() {
        3 | 4 => (1, digits.len()),
        6 | 8 => (2, digits.len() / 2),
        _ => return None,
    };
    let mut channels = [0f32; 4];
    channels[3] = 255.;
    for (index, channel) in channels.iter_mut().take(count).enumerate() {
        *channel = expand(digits.get(index * step..index * step + step)?)?;
    }
    Some(Rgba {
        r: channels[0],
        g: channels[1],
        b: channels[2],
        a: channels[3] / 255.,
    })
}

/// Parses a color, falling back when the value isn't one.
pub fn color_or(value: &str, fallback: &str) -> Rgba {
    parse(value).or_else(|| parse(fallback)).unwrap_or(BLACK)
}

/// Reads like a dark background: white text contrasts better than black.
pub fn is_dark(color: Rgba) -> bool {
    relative_luminance(color) < 0.179
}

pub fn readable_foreground(background: Rgba) -> Rgba {
    [SOFT_WHITE, SOFT_BLACK, WHITE, BLACK]
        .into_iter()
        .reduce(|best, candidate| {
            if contrast_ratio(candidate, background) > contrast_ratio(best, background) {
                candidate
            } else {
                best
            }
        })
        .unwrap_or(WHITE)
}

pub fn contrast_ratio(first: Rgba, second: Rgba) -> f32 {
    let (a, b) = (relative_luminance(first), relative_luminance(second));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Lightens or darkens `color` just enough to reach the contrast target.
pub fn ensure_contrast(color: Rgba, background: Rgba, minimum: f32) -> Rgba {
    adjust(color, contrast_target(background), |candidate| {
        contrast_ratio(candidate, background) >= minimum
    })
}

/// Like [`ensure_contrast`], but the color must also stay readable on its own
/// translucent tint, which is how active rows and chips render it.
pub fn ensure_tinted_contrast(color: Rgba, background: Rgba, tint: f32, minimum: f32) -> Rgba {
    adjust(color, contrast_target(background), |candidate| {
        let tinted = composite(background, candidate, tint);
        contrast_ratio(candidate, background) >= minimum
            && contrast_ratio(candidate, tinted) >= minimum
    })
}

/// The largest tint opacity, up to `preferred`, that keeps text legible.
pub fn contrast_safe_tint_alpha(
    foreground: Rgba,
    background: Rgba,
    preferred: f32,
    minimum: f32,
) -> f32 {
    let passes = |alpha: f32| {
        contrast_ratio(foreground, composite(background, foreground, alpha)) >= minimum
    };
    if passes(preferred) {
        return preferred;
    }
    let (mut low, mut high) = (0., preferred);
    for _ in 0..16 {
        let alpha = (low + high) / 2.;
        if passes(alpha) {
            low = alpha
        } else {
            high = alpha
        }
    }
    low
}

/// Paints `foreground` at `alpha` over an opaque `background`.
pub fn composite(background: Rgba, foreground: Rgba, alpha: f32) -> Rgba {
    Rgba::opaque(
        background.r + (foreground.r - background.r) * alpha,
        background.g + (foreground.g - background.g) * alpha,
        background.b + (foreground.b - background.b) * alpha,
    )
}

/// Perceptual interpolation keeps tinted ramps from passing through gray.
pub fn mix(first: Rgba, second: Rgba, amount: f32) -> Rgba {
    let start = rgb_to_oklab(first);
    let end = rgb_to_oklab(second);
    oklab_to_rgb(Oklab {
        l: start.l + (end.l - start.l) * amount,
        a: start.a + (end.a - start.a) * amount,
        b: start.b + (end.b - start.b) * amount,
    })
}

/// `color-mix(in srgb, color pct%, transparent)`.
pub fn soft(color: Rgba, amount: f32) -> Rgba {
    color.with_alpha(color.a * amount)
}

fn contrast_target(background: Rgba) -> Rgba {
    if contrast_ratio(WHITE, background) > contrast_ratio(BLACK, background) {
        WHITE
    } else {
        BLACK
    }
}

fn adjust(color: Rgba, target: Rgba, accepts: impl Fn(Rgba) -> bool) -> Rgba {
    if accepts(color) {
        return color;
    }
    let (mut low, mut high) = (0f32, 1f32);
    for _ in 0..16 {
        let amount = (low + high) / 2.;
        if accepts(mix(color, target, amount)) {
            high = amount
        } else {
            low = amount
        }
    }
    mix(color, target, high)
}

fn linearize(channel: f32) -> f32 {
    let value = channel / 255.;
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

pub fn relative_luminance(color: Rgba) -> f32 {
    0.2126 * linearize(color.r) + 0.7152 * linearize(color.g) + 0.0722 * linearize(color.b)
}

struct Oklab {
    l: f32,
    a: f32,
    b: f32,
}

fn rgb_to_oklab(color: Rgba) -> Oklab {
    let (red, green, blue) = (linearize(color.r), linearize(color.g), linearize(color.b));
    let l = (0.412_221_46 * red + 0.536_332_55 * green + 0.051_445_995 * blue).cbrt();
    let m = (0.211_903_5 * red + 0.680_699_5 * green + 0.107_396_96 * blue).cbrt();
    let s = (0.088_302_46 * red + 0.281_718_85 * green + 0.629_978_7 * blue).cbrt();
    Oklab {
        l: 0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        a: 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        b: 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    }
}

fn oklab_to_rgb(color: Oklab) -> Rgba {
    let l = (color.l + 0.396_337_78 * color.a + 0.215_803_76 * color.b).powi(3);
    let m = (color.l - 0.105_561_346 * color.a - 0.063_854_17 * color.b).powi(3);
    let s = (color.l - 0.089_484_18 * color.a - 1.291_485_5 * color.b).powi(3);
    let encode = |channel: f32| {
        let value = if channel <= 0.003_130_8 {
            channel * 12.92
        } else {
            1.055 * channel.powf(1. / 2.4) - 0.055
        };
        (value.clamp(0., 1.) * 255.).round()
    };
    Rgba::opaque(
        encode(4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s),
        encode(-1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s),
        encode(-0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s),
    )
}
