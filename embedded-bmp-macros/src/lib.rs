use proc_macro::TokenStream;
use quote::quote;
use std::{
    env,
    path::{Path, PathBuf},
};
use syn::{
    Error, Ident, LitBool, LitInt, LitStr, Result, Token,
    parse::{Parse, ParseStream},
    parse_macro_input,
};

/// Convert a BMP file into an embedded-graphics 1bpp `ImageRaw`.
///
/// The path is resolved relative to the crate that invokes the macro.
///
/// ```ignore
/// use embedded_bmp_macros::bmp_image_raw;
/// use embedded_graphics::{image::Image, prelude::*};
///
/// let raw = bmp_image_raw!("assets/logo.bmp", threshold = 128);
/// Image::new(&raw, Point::zero()).draw(&mut display)?;
/// ```
#[proc_macro]
pub fn bmp_image_raw(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as BmpInput);

    match expand_bmp_image_raw(input) {
        Ok(tokens) => tokens.into(),
        Err(error) => error.to_compile_error().into(),
    }
}

struct BmpInput {
    path: LitStr,
    threshold: u8,
    invert: bool,
}

impl Parse for BmpInput {
    fn parse(input: ParseStream<'_>) -> Result<Self> {
        let path = input.parse::<LitStr>()?;
        let mut threshold = 128;
        let mut invert = false;

        while input.peek(Token![,]) {
            input.parse::<Token![,]>()?;

            if input.is_empty() {
                break;
            }

            let option = input.parse::<Ident>()?;
            input.parse::<Token![=]>()?;

            match option.to_string().as_str() {
                "threshold" => {
                    let value = input.parse::<LitInt>()?;
                    let parsed = value.base10_parse::<u16>()?;

                    if parsed > u8::MAX as u16 {
                        return Err(Error::new(
                            value.span(),
                            "threshold must be between 0 and 255",
                        ));
                    }

                    threshold = parsed as u8;
                }
                "invert" => {
                    invert = input.parse::<LitBool>()?.value;
                }
                _ => {
                    return Err(Error::new(
                        option.span(),
                        "unsupported option; expected `threshold` or `invert`",
                    ));
                }
            }
        }

        Ok(Self {
            path,
            threshold,
            invert,
        })
    }
}

fn expand_bmp_image_raw(input: BmpInput) -> Result<proc_macro2::TokenStream> {
    let path = resolve_input_path(&input.path)?;
    let (width, bytes) = read_bmp_as_binary(&path, input.threshold, input.invert)
        .map_err(|message| Error::new(input.path.span(), message))?;
    let include_path = path.to_string_lossy();
    let include_path = proc_macro2::Literal::string(&include_path);
    let bytes = bytes
        .iter()
        .map(|byte| proc_macro2::Literal::u8_suffixed(*byte));

    Ok(quote! {{
        const _: &[u8] = include_bytes!(#include_path);
        const DATA: &[u8] = &[#(#bytes),*];

        ::embedded_graphics::image::ImageRaw::<
            ::embedded_graphics::pixelcolor::BinaryColor,
        >::new(DATA, #width)
    }})
}

fn resolve_input_path(path: &LitStr) -> Result<PathBuf> {
    let input = PathBuf::from(path.value());

    if input.is_absolute() {
        return Ok(input);
    }

    let manifest_dir = env::var("CARGO_MANIFEST_DIR").map_err(|_| {
        Error::new(
            path.span(),
            "CARGO_MANIFEST_DIR is not set; use an absolute BMP path",
        )
    })?;

    Ok(Path::new(&manifest_dir).join(input))
}

fn read_bmp_as_binary(
    path: &Path,
    threshold: u8,
    invert: bool,
) -> std::result::Result<(u32, Vec<u8>), String> {
    let image = image::open(path)
        .map_err(|error| format!("failed to read BMP `{}`: {error}", path.display()))?
        .to_luma8();
    let width = image.width();

    if width == 0 || image.height() == 0 {
        return Err(format!("BMP `{}` has zero width or height", path.display()));
    }

    Ok((width, pack_binary_pixels(&image, threshold, invert)))
}

fn pack_binary_pixels(image: &image::GrayImage, threshold: u8, invert: bool) -> Vec<u8> {
    let width = image.width() as usize;
    let height = image.height() as usize;
    let bytes_per_row = width.div_ceil(8);
    let mut data = vec![0; bytes_per_row * height];

    for y in 0..height {
        for x in 0..width {
            let luminance = image.get_pixel(x as u32, y as u32).0[0];
            let mut on = luminance >= threshold;

            if invert {
                on = !on;
            }

            if on {
                let index = y * bytes_per_row + x / 8;
                data[index] |= 0x80 >> (x % 8);
            }
        }
    }

    data
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{GrayImage, Luma};

    #[test]
    fn packs_binary_pixels_msb_first_with_row_padding() {
        let mut image = GrayImage::new(10, 2);

        for x in [0, 2, 4, 6, 8] {
            image.put_pixel(x, 0, Luma([255]));
        }

        for x in [1, 3, 5, 7, 9] {
            image.put_pixel(x, 1, Luma([255]));
        }

        let data = pack_binary_pixels(&image, 128, false);

        assert_eq!(data, [0b1010_1010, 0b1000_0000, 0b0101_0101, 0b0100_0000]);
    }

    #[test]
    fn supports_inverted_thresholding() {
        let image = GrayImage::from_fn(2, 1, |x, _| if x == 0 { Luma([20]) } else { Luma([230]) });

        let data = pack_binary_pixels(&image, 128, true);

        assert_eq!(data, [0b1000_0000]);
    }
}
