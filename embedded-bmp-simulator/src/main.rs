use image::{
    GrayImage, Luma, RgbaImage,
    imageops::{self, FilterType},
};
use serde::{Deserialize, Serialize};
use std::{
    env,
    error::Error,
    fs::File,
    io::{self, Write},
    path::{Path, PathBuf},
    process,
};

type AppResult<T> = Result<T, Box<dyn Error>>;

const MAX_EDITOR_DIMENSION: u32 = 8192;

fn main() {
    if let Err(error) = run() {
        eprintln!("error: {error}");
        process::exit(1);
    }
}

fn run() -> AppResult<()> {
    let mut args = env::args().skip(1).collect::<Vec<_>>();

    if args.is_empty() {
        return run_tauri_app();
    }

    if is_help_flag(&args[0]) {
        print_help();
        return Ok(());
    }

    let command = args.remove(0);

    match command.as_str() {
        "convert" => {
            if args.iter().any(|arg| is_help_flag(arg)) {
                print_convert_help();
                return Ok(());
            }

            let options = parse_convert_options(&args)?;
            let bitmap = load_binary_bitmap(&options.common)?;
            let mut output = File::create(&options.output)?;
            write_1bpp_bmp(&mut output, &bitmap)?;

            eprintln!(
                "wrote {} ({}x{}, {} bitmap bytes)",
                options.output.display(),
                bitmap.width,
                bitmap.height,
                bitmap.data.len()
            );
        }
        "edit" | "preview" => run_tauri_app()?,
        other => {
            return Err(invalid_input(format!(
                "unknown command `{other}`; expected edit or convert"
            )));
        }
    }

    Ok(())
}

fn run_tauri_app() -> AppResult<()> {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            load_image,
            render_preview,
            save_bmp,
            save_binary_bmp,
            save_edited_bmp
        ])
        .run(tauri::generate_context!())
        .map_err(|error| invalid_input(format!("failed to start Tauri app: {error}")))
}

#[derive(Clone, Debug)]
struct CommonOptions {
    input: PathBuf,
    width: Option<u32>,
    height: Option<u32>,
    threshold: u8,
    invert: bool,
    filter: FilterType,
}

#[derive(Clone, Debug)]
struct CommonOptionsBuilder {
    input: Option<PathBuf>,
    width: Option<u32>,
    height: Option<u32>,
    threshold: u8,
    invert: bool,
    filter: FilterType,
}

impl Default for CommonOptionsBuilder {
    fn default() -> Self {
        Self {
            input: None,
            width: None,
            height: None,
            threshold: 128,
            invert: false,
            filter: FilterType::Nearest,
        }
    }
}

impl CommonOptionsBuilder {
    fn finish(self) -> AppResult<CommonOptions> {
        let input = self
            .input
            .ok_or_else(|| invalid_input("missing required --input <IMAGE>"))?;

        Ok(CommonOptions {
            input,
            width: self.width,
            height: self.height,
            threshold: self.threshold,
            invert: self.invert,
            filter: self.filter,
        })
    }
}

#[derive(Clone, Debug)]
struct ConvertOptions {
    common: CommonOptions,
    output: PathBuf,
}

#[derive(Clone, Debug, Deserialize)]
struct RenderRequest {
    path: String,
    width: u32,
    height: u32,
    threshold: u8,
    invert: bool,
    filter: String,
    output_mode: String,
}

#[derive(Clone, Debug, Deserialize)]
struct SaveBmpRequest {
    render: RenderRequest,
    output_path: String,
}

#[derive(Clone, Debug, Deserialize)]
struct BinaryBitmapPayload {
    width: u32,
    height: u32,
    bytes_per_row: usize,
    data: Vec<u8>,
}

#[derive(Clone, Debug, Deserialize)]
struct SaveBinaryBmpRequest {
    bitmap: BinaryBitmapPayload,
    output_path: String,
}

#[derive(Clone, Debug, Deserialize)]
struct EditedImagePayload {
    width: u32,
    height: u32,
    output_mode: String,
    rgba: Vec<u8>,
}

#[derive(Clone, Debug, Deserialize)]
struct SaveEditedBmpRequest {
    image: EditedImagePayload,
    output_path: String,
}

#[derive(Clone, Debug, Serialize)]
struct ImageInfo {
    path: String,
    width: u32,
    height: u32,
    default_bmp_output: String,
}

#[derive(Clone, Debug, Serialize)]
struct PreviewResponse {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    data_len: usize,
    on_pixels: Option<usize>,
    output_mode: String,
    bytes_per_row: Option<usize>,
    binary_data: Option<Vec<u8>>,
}

#[derive(Clone, Debug, Serialize)]
struct OperationResult {
    path: String,
    message: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum OutputMode {
    Rgb24,
    Gray8,
    Binary1,
}

impl OutputMode {
    fn parse(value: &str) -> AppResult<Self> {
        match value.to_ascii_lowercase().as_str() {
            "rgb24" | "color" | "color24" => Ok(Self::Rgb24),
            "gray8" | "grey8" | "grayscale" | "greyscale" => Ok(Self::Gray8),
            "binary1" | "mono1" | "1bpp" | "binary" => Ok(Self::Binary1),
            _ => Err(invalid_input(
                "output_mode must be rgb24, gray8, or binary1",
            )),
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Rgb24 => "rgb24",
            Self::Gray8 => "gray8",
            Self::Binary1 => "binary1",
        }
    }
}

impl BinaryBitmapPayload {
    fn try_into_bitmap(self) -> AppResult<BinaryBitmap> {
        validate_editor_dimensions(self.width, self.height, "binary bitmap")?;

        let expected_bytes_per_row = (self.width as usize).div_ceil(8);

        if self.bytes_per_row != expected_bytes_per_row {
            return Err(invalid_input(format!(
                "invalid bytes_per_row {}; expected {}",
                self.bytes_per_row, expected_bytes_per_row
            )));
        }

        let expected_len = self
            .bytes_per_row
            .checked_mul(self.height as usize)
            .ok_or_else(|| invalid_input("binary bitmap data is too large"))?;

        if self.data.len() != expected_len {
            return Err(invalid_input(format!(
                "invalid binary data length {}; expected {}",
                self.data.len(),
                expected_len
            )));
        }

        Ok(BinaryBitmap {
            width: self.width,
            height: self.height,
            bytes_per_row: self.bytes_per_row,
            data: self.data,
        })
    }
}

impl EditedImagePayload {
    fn try_into_rendered_image(self) -> AppResult<RenderedImage> {
        validate_editor_dimensions(self.width, self.height, "edited image")?;

        let expected_len = (self.width as usize)
            .checked_mul(self.height as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| invalid_input("edited image data is too large"))?;

        if self.rgba.len() != expected_len {
            return Err(invalid_input(format!(
                "invalid edited image data length {}; expected {}",
                self.rgba.len(),
                expected_len
            )));
        }

        let output_mode = OutputMode::parse(&self.output_mode)?;
        let rgba = RgbaImage::from_raw(self.width, self.height, self.rgba)
            .ok_or_else(|| invalid_input("edited image RGBA data is invalid"))?;

        Ok(match output_mode {
            OutputMode::Rgb24 => RenderedImage::Rgb24 {
                width: self.width,
                height: self.height,
                rgba,
            },
            OutputMode::Gray8 => RenderedImage::Gray8 {
                width: self.width,
                height: self.height,
                gray: rgba_to_gray(&rgba),
            },
            OutputMode::Binary1 => {
                RenderedImage::Binary1(BinaryBitmap::from_gray(&rgba_to_gray(&rgba), 128, false))
            }
        })
    }
}

enum RenderedImage {
    Rgb24 {
        width: u32,
        height: u32,
        rgba: RgbaImage,
    },
    Gray8 {
        width: u32,
        height: u32,
        gray: GrayImage,
    },
    Binary1(BinaryBitmap),
}

impl RenderedImage {
    fn output_mode(&self) -> OutputMode {
        match self {
            Self::Rgb24 { .. } => OutputMode::Rgb24,
            Self::Gray8 { .. } => OutputMode::Gray8,
            Self::Binary1(_) => OutputMode::Binary1,
        }
    }

    fn write_bmp<W: Write>(&self, writer: &mut W) -> io::Result<()> {
        match self {
            Self::Rgb24 {
                width,
                height,
                rgba,
            } => write_rgb24_bmp(writer, *width, *height, rgba),
            Self::Gray8 {
                width,
                height,
                gray,
            } => write_gray8_bmp(writer, *width, *height, gray),
            Self::Binary1(bitmap) => write_1bpp_bmp(writer, bitmap),
        }
    }

    fn into_preview_response(self) -> PreviewResponse {
        match self {
            Self::Rgb24 {
                width,
                height,
                rgba,
            } => PreviewResponse {
                width,
                height,
                data_len: width as usize * height as usize * 3,
                on_pixels: None,
                output_mode: OutputMode::Rgb24.as_str().to_string(),
                bytes_per_row: None,
                binary_data: None,
                rgba: rgba.into_raw(),
            },
            Self::Gray8 {
                width,
                height,
                gray,
            } => PreviewResponse {
                width,
                height,
                data_len: width as usize * height as usize,
                on_pixels: None,
                output_mode: OutputMode::Gray8.as_str().to_string(),
                bytes_per_row: None,
                binary_data: None,
                rgba: gray_to_rgba_bytes(&gray),
            },
            Self::Binary1(bitmap) => {
                let rgba = binary_bitmap_to_rgba(&bitmap);
                let data_len = bitmap.data.len();
                let on_pixels = bitmap.on_pixels();
                let bytes_per_row = bitmap.bytes_per_row;
                let width = bitmap.width;
                let height = bitmap.height;
                let binary_data = bitmap.data;

                PreviewResponse {
                    width,
                    height,
                    data_len,
                    on_pixels: Some(on_pixels),
                    output_mode: OutputMode::Binary1.as_str().to_string(),
                    bytes_per_row: Some(bytes_per_row),
                    binary_data: Some(binary_data),
                    rgba,
                }
            }
        }
    }
}

#[tauri::command]
fn load_image(path: String) -> Result<ImageInfo, String> {
    let source = read_source_image(Path::new(path.trim())).map_err(|error| error.to_string())?;

    Ok(ImageInfo {
        path: path_to_string(&source.path),
        width: source.width(),
        height: source.height(),
        default_bmp_output: path_to_string(&default_bmp_output_path(&source.path)),
    })
}

#[tauri::command]
fn render_preview(request: RenderRequest) -> Result<PreviewResponse, String> {
    let rendered = rendered_image_from_request(&request).map_err(|error| error.to_string())?;

    Ok(rendered.into_preview_response())
}

#[tauri::command]
fn save_bmp(request: SaveBmpRequest) -> Result<OperationResult, String> {
    let rendered =
        rendered_image_from_request(&request.render).map_err(|error| error.to_string())?;
    let output_path = PathBuf::from(request.output_path.trim());
    let mut output = File::create(&output_path).map_err(|error| error.to_string())?;

    rendered
        .write_bmp(&mut output)
        .map_err(|error| error.to_string())?;

    Ok(OperationResult {
        path: path_to_string(&output_path),
        message: format!("saved {} BMP", rendered.output_mode().as_str()),
    })
}

#[tauri::command]
fn save_binary_bmp(request: SaveBinaryBmpRequest) -> Result<OperationResult, String> {
    let bitmap = request
        .bitmap
        .try_into_bitmap()
        .map_err(|error| error.to_string())?;
    let output_path = PathBuf::from(request.output_path.trim());
    let mut output = File::create(&output_path).map_err(|error| error.to_string())?;

    write_1bpp_bmp(&mut output, &bitmap).map_err(|error| error.to_string())?;

    Ok(OperationResult {
        path: path_to_string(&output_path),
        message: String::from("saved edited binary1 BMP"),
    })
}

#[tauri::command]
fn save_edited_bmp(request: SaveEditedBmpRequest) -> Result<OperationResult, String> {
    let rendered = request
        .image
        .try_into_rendered_image()
        .map_err(|error| error.to_string())?;
    let output_path = PathBuf::from(request.output_path.trim());
    let mut output = File::create(&output_path).map_err(|error| error.to_string())?;

    rendered
        .write_bmp(&mut output)
        .map_err(|error| error.to_string())?;

    Ok(OperationResult {
        path: path_to_string(&output_path),
        message: format!("saved edited {} BMP", rendered.output_mode().as_str()),
    })
}

fn rendered_image_from_request(request: &RenderRequest) -> AppResult<RenderedImage> {
    let width = request.width.clamp(1, MAX_EDITOR_DIMENSION);
    let height = request.height.clamp(1, MAX_EDITOR_DIMENSION);
    let source = read_source_image(Path::new(request.path.trim()))?;
    let filter = parse_filter(&request.filter)?;
    let output_mode = OutputMode::parse(&request.output_mode)?;
    let rgba = resize_rgba(&source.rgba, width, height, filter);

    Ok(match output_mode {
        OutputMode::Rgb24 => RenderedImage::Rgb24 {
            width,
            height,
            rgba,
        },
        OutputMode::Gray8 => RenderedImage::Gray8 {
            width,
            height,
            gray: rgba_to_gray(&rgba),
        },
        OutputMode::Binary1 => RenderedImage::Binary1(BinaryBitmap::from_gray(
            &rgba_to_gray(&rgba),
            request.threshold,
            request.invert,
        )),
    })
}

fn parse_convert_options(args: &[String]) -> AppResult<ConvertOptions> {
    let mut common = CommonOptionsBuilder::default();
    let mut output = None;
    let mut index = 0;

    while index < args.len() {
        if parse_common_option(args, &mut index, &mut common)? {
            continue;
        }

        match args[index].as_str() {
            "--output" | "-o" => {
                index += 1;
                output = Some(PathBuf::from(required_value(args, index, "--output")?));
                index += 1;
            }
            flag => return Err(invalid_input(format!("unknown convert option `{flag}`"))),
        }
    }

    let output = output.ok_or_else(|| invalid_input("missing required --output <BMP>"))?;

    Ok(ConvertOptions {
        common: common.finish()?,
        output,
    })
}

fn parse_common_option(
    args: &[String],
    index: &mut usize,
    common: &mut CommonOptionsBuilder,
) -> AppResult<bool> {
    match args[*index].as_str() {
        "--input" | "-i" => {
            *index += 1;
            common.input = Some(PathBuf::from(required_value(args, *index, "--input")?));
            *index += 1;
        }
        "--width" | "-w" => {
            *index += 1;
            let width = parse_u32(required_value(args, *index, "--width")?, "--width")?;

            if width == 0 {
                return Err(invalid_input("--width must be greater than 0"));
            }

            common.width = Some(width);
            *index += 1;
        }
        "--height" | "-h" => {
            *index += 1;
            let height = parse_u32(required_value(args, *index, "--height")?, "--height")?;

            if height == 0 {
                return Err(invalid_input("--height must be greater than 0"));
            }

            common.height = Some(height);
            *index += 1;
        }
        "--size" => {
            *index += 1;
            let (width, height) = parse_size(required_value(args, *index, "--size")?)?;
            common.width = Some(width);
            common.height = Some(height);
            *index += 1;
        }
        "--threshold" | "-t" => {
            *index += 1;
            common.threshold = parse_threshold(required_value(args, *index, "--threshold")?)?;
            *index += 1;
        }
        "--invert" => {
            common.invert = true;
            *index += 1;
        }
        "--filter" => {
            *index += 1;
            common.filter = parse_filter(required_value(args, *index, "--filter")?)?;
            *index += 1;
        }
        _ => return Ok(false),
    }

    Ok(true)
}

fn required_value<'a>(args: &'a [String], index: usize, flag: &str) -> AppResult<&'a str> {
    args.get(index)
        .map(String::as_str)
        .ok_or_else(|| invalid_input(format!("{flag} requires a value")))
}

fn parse_u32(value: &str, flag: &str) -> AppResult<u32> {
    value
        .parse::<u32>()
        .map_err(|_| invalid_input(format!("{flag} requires an unsigned integer")))
}

fn parse_threshold(value: &str) -> AppResult<u8> {
    value
        .parse::<u8>()
        .map_err(|_| invalid_input("--threshold must be between 0 and 255"))
}

fn parse_size(value: &str) -> AppResult<(u32, u32)> {
    let (width, height) = value
        .split_once('x')
        .or_else(|| value.split_once('X'))
        .ok_or_else(|| invalid_input("--size must use WIDTHxHEIGHT, for example 128x64"))?;
    let width = parse_u32(width, "--size width")?;
    let height = parse_u32(height, "--size height")?;

    if width == 0 || height == 0 {
        return Err(invalid_input("--size dimensions must be greater than 0"));
    }

    Ok((width, height))
}

fn parse_filter(value: &str) -> AppResult<FilterType> {
    match value.to_ascii_lowercase().as_str() {
        "nearest" => Ok(FilterType::Nearest),
        "triangle" => Ok(FilterType::Triangle),
        "catmullrom" | "catmull-rom" => Ok(FilterType::CatmullRom),
        "gaussian" => Ok(FilterType::Gaussian),
        "lanczos3" | "lanczos" => Ok(FilterType::Lanczos3),
        _ => Err(invalid_input(
            "--filter must be nearest, triangle, catmullrom, gaussian, or lanczos3",
        )),
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct BinaryBitmap {
    width: u32,
    height: u32,
    bytes_per_row: usize,
    data: Vec<u8>,
}

impl BinaryBitmap {
    fn from_gray(image: &GrayImage, threshold: u8, invert: bool) -> Self {
        let width = image.width();
        let height = image.height();
        let bytes_per_row = (width as usize).div_ceil(8);
        let mut data = vec![0; bytes_per_row * height as usize];

        for y in 0..height as usize {
            for x in 0..width as usize {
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

        Self {
            width,
            height,
            bytes_per_row,
            data,
        }
    }

    fn is_on(&self, x: u32, y: u32) -> bool {
        let index = y as usize * self.bytes_per_row + x as usize / 8;
        self.data[index] & (0x80 >> (x % 8)) != 0
    }

    fn on_pixels(&self) -> usize {
        let mut count = 0;

        for y in 0..self.height {
            for x in 0..self.width {
                if self.is_on(x, y) {
                    count += 1;
                }
            }
        }

        count
    }
}

#[derive(Clone)]
struct SourceImage {
    path: PathBuf,
    rgba: RgbaImage,
}

impl SourceImage {
    fn width(&self) -> u32 {
        self.rgba.width()
    }

    fn height(&self) -> u32 {
        self.rgba.height()
    }
}

fn read_source_image(path: &Path) -> AppResult<SourceImage> {
    let rgba = image::open(path)?.to_rgba8();

    if rgba.width() == 0 || rgba.height() == 0 {
        return Err(invalid_input("source image has zero width or height"));
    }

    Ok(SourceImage {
        path: path.to_path_buf(),
        rgba,
    })
}

fn load_binary_bitmap(options: &CommonOptions) -> AppResult<BinaryBitmap> {
    let source = read_source_image(&options.input)?;
    let (width, height) = target_dimensions(
        source.width(),
        source.height(),
        options.width,
        options.height,
    )?;

    Ok(build_binary_bitmap(
        &source.rgba,
        width,
        height,
        options.threshold,
        options.invert,
        options.filter,
    ))
}

fn build_binary_bitmap(
    rgba: &RgbaImage,
    width: u32,
    height: u32,
    threshold: u8,
    invert: bool,
    filter: FilterType,
) -> BinaryBitmap {
    let rgba = resize_rgba(rgba, width, height, filter);
    let gray = rgba_to_gray(&rgba);

    BinaryBitmap::from_gray(&gray, threshold, invert)
}

fn resize_rgba(rgba: &RgbaImage, width: u32, height: u32, filter: FilterType) -> RgbaImage {
    if width == rgba.width() && height == rgba.height() {
        rgba.clone()
    } else {
        imageops::resize(rgba, width, height, filter)
    }
}

fn rgba_to_gray(rgba: &RgbaImage) -> GrayImage {
    GrayImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let [r, g, b, _a] = rgba.get_pixel(x, y).0;
        let luminance = (u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114 + 500) / 1000;

        Luma([luminance as u8])
    })
}

fn gray_to_rgba_bytes(gray: &GrayImage) -> Vec<u8> {
    let mut rgba = Vec::with_capacity(gray.width() as usize * gray.height() as usize * 4);

    for pixel in gray.pixels() {
        let value = pixel.0[0];

        rgba.extend_from_slice(&[value, value, value, 255]);
    }

    rgba
}

fn binary_bitmap_to_rgba(bitmap: &BinaryBitmap) -> Vec<u8> {
    let mut rgba = Vec::with_capacity(bitmap.width as usize * bitmap.height as usize * 4);

    for y in 0..bitmap.height {
        for x in 0..bitmap.width {
            let value = if bitmap.is_on(x, y) { 255 } else { 0 };

            rgba.extend_from_slice(&[value, value, value, 255]);
        }
    }

    rgba
}

fn target_dimensions(
    source_width: u32,
    source_height: u32,
    requested_width: Option<u32>,
    requested_height: Option<u32>,
) -> AppResult<(u32, u32)> {
    if source_width == 0 || source_height == 0 {
        return Err(invalid_input("source image has zero width or height"));
    }

    match (requested_width, requested_height) {
        (Some(width), Some(height)) => Ok((width, height)),
        (Some(width), None) => Ok((
            width,
            scale_dimension(source_height, width, source_width, "--width")?,
        )),
        (None, Some(height)) => Ok((
            scale_dimension(source_width, height, source_height, "--height")?,
            height,
        )),
        (None, None) => Ok((source_width, source_height)),
    }
}

fn scale_dimension(source: u32, requested: u32, basis: u32, flag: &str) -> AppResult<u32> {
    let numerator = source as u64 * requested as u64 + basis as u64 / 2;
    let scaled = numerator / basis as u64;

    if scaled == 0 || scaled > u32::MAX as u64 {
        return Err(invalid_input(format!(
            "{flag} would produce an invalid aspect-ratio dimension"
        )));
    }

    Ok(scaled as u32)
}

fn write_1bpp_bmp<W: Write>(writer: &mut W, bitmap: &BinaryBitmap) -> io::Result<()> {
    let width = bitmap.width;
    let height = bitmap.height;

    validate_bmp_dimensions(width, height)?;

    let bmp_row_bytes = bmp_row_bytes(width, 1)?;
    let image_size = checked_u32(
        bmp_row_bytes
            .checked_mul(height as usize)
            .ok_or_else(|| io_invalid("BMP image data is too large"))?,
        "BMP image data is too large",
    )?;
    let pixel_offset = 14 + 40 + 8;
    let file_size = checked_u32(
        pixel_offset as usize + image_size as usize,
        "BMP is too large",
    )?;

    writer.write_all(b"BM")?;
    write_u32(writer, file_size)?;
    write_u16(writer, 0)?;
    write_u16(writer, 0)?;
    write_u32(writer, pixel_offset)?;

    write_info_header(writer, width, height, 1, image_size, 2)?;

    writer.write_all(&[0, 0, 0, 0])?;
    writer.write_all(&[255, 255, 255, 0])?;

    let mut row = vec![0; bmp_row_bytes];

    for y in (0..height as usize).rev() {
        row.fill(0);

        let start = y * bitmap.bytes_per_row;
        let end = start + bitmap.bytes_per_row;
        row[..bitmap.bytes_per_row].copy_from_slice(&bitmap.data[start..end]);

        writer.write_all(&row)?;
    }

    Ok(())
}

fn write_gray8_bmp<W: Write>(
    writer: &mut W,
    width: u32,
    height: u32,
    gray: &GrayImage,
) -> io::Result<()> {
    validate_bmp_dimensions(width, height)?;

    let bmp_row_bytes = bmp_row_bytes(width, 8)?;
    let image_size = checked_u32(
        bmp_row_bytes
            .checked_mul(height as usize)
            .ok_or_else(|| io_invalid("BMP image data is too large"))?,
        "BMP image data is too large",
    )?;
    let pixel_offset = 14 + 40 + 256 * 4;
    let file_size = checked_u32(
        pixel_offset as usize + image_size as usize,
        "BMP is too large",
    )?;

    writer.write_all(b"BM")?;
    write_u32(writer, file_size)?;
    write_u16(writer, 0)?;
    write_u16(writer, 0)?;
    write_u32(writer, pixel_offset)?;

    write_info_header(writer, width, height, 8, image_size, 256)?;

    for value in 0..=255u8 {
        writer.write_all(&[value, value, value, 0])?;
    }

    let mut row = vec![0; bmp_row_bytes];

    for y in (0..height).rev() {
        row.fill(0);

        for x in 0..width {
            row[x as usize] = gray.get_pixel(x, y).0[0];
        }

        writer.write_all(&row)?;
    }

    Ok(())
}

fn write_rgb24_bmp<W: Write>(
    writer: &mut W,
    width: u32,
    height: u32,
    rgba: &RgbaImage,
) -> io::Result<()> {
    validate_bmp_dimensions(width, height)?;

    let bmp_row_bytes = bmp_row_bytes(width, 24)?;
    let image_size = checked_u32(
        bmp_row_bytes
            .checked_mul(height as usize)
            .ok_or_else(|| io_invalid("BMP image data is too large"))?,
        "BMP image data is too large",
    )?;
    let pixel_offset = 14 + 40;
    let file_size = checked_u32(
        pixel_offset as usize + image_size as usize,
        "BMP is too large",
    )?;

    writer.write_all(b"BM")?;
    write_u32(writer, file_size)?;
    write_u16(writer, 0)?;
    write_u16(writer, 0)?;
    write_u32(writer, pixel_offset)?;

    write_info_header(writer, width, height, 24, image_size, 0)?;

    let mut row = vec![0; bmp_row_bytes];

    for y in (0..height).rev() {
        row.fill(0);

        for x in 0..width {
            let [r, g, b, _a] = rgba.get_pixel(x, y).0;
            let index = x as usize * 3;

            row[index] = b;
            row[index + 1] = g;
            row[index + 2] = r;
        }

        writer.write_all(&row)?;
    }

    Ok(())
}

fn write_info_header<W: Write>(
    writer: &mut W,
    width: u32,
    height: u32,
    bits_per_pixel: u16,
    image_size: u32,
    color_table_entries: u32,
) -> io::Result<()> {
    write_u32(writer, 40)?;
    write_i32(writer, width as i32)?;
    write_i32(writer, height as i32)?;
    write_u16(writer, 1)?;
    write_u16(writer, bits_per_pixel)?;
    write_u32(writer, 0)?;
    write_u32(writer, image_size)?;
    write_i32(writer, 2_835)?;
    write_i32(writer, 2_835)?;
    write_u32(writer, color_table_entries)?;
    write_u32(writer, color_table_entries)?;

    Ok(())
}

fn default_bmp_output_path(input: &Path) -> PathBuf {
    with_file_suffix(input, "-converted", "bmp")
}

fn with_file_suffix(input: &Path, suffix: &str, extension: &str) -> PathBuf {
    let parent = input.parent().unwrap_or_else(|| Path::new(""));
    let stem = input
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("image");

    parent.join(format!("{stem}{suffix}.{extension}"))
}

fn path_to_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn validate_bmp_dimensions(width: u32, height: u32) -> io::Result<()> {
    if width == 0 || height == 0 {
        return Err(io_invalid("BMP dimensions must be greater than 0"));
    }

    if width > i32::MAX as u32 || height > i32::MAX as u32 {
        return Err(io_invalid(
            "BMP dimensions must fit in signed 32-bit fields",
        ));
    }

    Ok(())
}

fn validate_editor_dimensions(width: u32, height: u32, label: &str) -> AppResult<()> {
    if width == 0 || height == 0 {
        return Err(invalid_input(format!(
            "{label} dimensions must be greater than 0"
        )));
    }

    if width > MAX_EDITOR_DIMENSION || height > MAX_EDITOR_DIMENSION {
        return Err(invalid_input(format!(
            "{label} dimensions must be at most {MAX_EDITOR_DIMENSION}px"
        )));
    }

    Ok(())
}

fn bmp_row_bytes(width: u32, bits_per_pixel: usize) -> io::Result<usize> {
    let row_bits = (width as usize)
        .checked_mul(bits_per_pixel)
        .ok_or_else(|| io_invalid("BMP row is too large"))?;

    row_bits
        .div_ceil(32)
        .checked_mul(4)
        .ok_or_else(|| io_invalid("BMP row is too large"))
}

fn checked_u32(value: usize, message: &str) -> io::Result<u32> {
    u32::try_from(value).map_err(|_| io_invalid(message))
}

fn write_u16<W: Write>(writer: &mut W, value: u16) -> io::Result<()> {
    writer.write_all(&value.to_le_bytes())
}

fn write_u32<W: Write>(writer: &mut W, value: u32) -> io::Result<()> {
    writer.write_all(&value.to_le_bytes())
}

fn write_i32<W: Write>(writer: &mut W, value: i32) -> io::Result<()> {
    writer.write_all(&value.to_le_bytes())
}

fn invalid_input(message: impl Into<String>) -> Box<dyn Error> {
    Box::new(io::Error::new(io::ErrorKind::InvalidInput, message.into()))
}

fn io_invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.into())
}

fn is_help_flag(arg: &str) -> bool {
    matches!(arg, "-?" | "--help")
}

fn print_help() {
    println!(
        r#"embedded-bmp-simulator

USAGE:
  embedded-bmp-simulator
  embedded-bmp-simulator edit
  embedded-bmp-simulator convert --input in.image --output out.bmp [options]

COMMANDS:
  edit      Open the Tauri image-to-BMP editor.
  convert   Convert any supported input image to a real 1bpp BMP.

COMMON OPTIONS:
  -i, --input <IMAGE>        Input image path.
  -w, --width <PX>           Output width. Keeps aspect ratio if height is absent.
  -h, --height <PX>          Output height. Keeps aspect ratio if width is absent.
      --size <WIDTHxHEIGHT>  Output size.
  -t, --threshold <0-255>    Binary threshold. Default: 128.
      --invert               Invert the binary result.
      --filter <NAME>        nearest, triangle, catmullrom, gaussian, lanczos3.
"#
    );
}

fn print_convert_help() {
    println!(
        r#"USAGE:
  embedded-bmp-simulator convert --input in.image --output out.bmp [options]

EXAMPLE:
  embedded-bmp-simulator convert -i logo.png -o logo-1bpp.bmp --size 128x64 --threshold 180
"#
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{GrayImage, ImageFormat, Luma, Rgba};

    #[test]
    fn target_dimensions_keep_aspect_ratio_from_width() {
        assert_eq!(
            target_dimensions(200, 100, Some(50), None).unwrap(),
            (50, 25)
        );
    }

    #[test]
    fn target_dimensions_keep_aspect_ratio_from_height() {
        assert_eq!(
            target_dimensions(200, 100, None, Some(25)).unwrap(),
            (50, 25)
        );
    }

    #[test]
    fn binary_bitmap_packs_msb_first() {
        let mut image = GrayImage::new(9, 1);

        for x in [0, 2, 4, 6, 8] {
            image.put_pixel(x, 0, Luma([255]));
        }

        let bitmap = BinaryBitmap::from_gray(&image, 128, false);

        assert_eq!(bitmap.bytes_per_row, 2);
        assert_eq!(bitmap.data, [0b1010_1010, 0b1000_0000]);
        assert_eq!(bitmap.on_pixels(), 5);
    }

    #[test]
    fn write_bmp_uses_one_bit_header_and_bottom_up_rows() {
        let bitmap = BinaryBitmap {
            width: 8,
            height: 2,
            bytes_per_row: 1,
            data: vec![0b1010_0000, 0b0101_0000],
        };
        let mut output = Vec::new();

        write_1bpp_bmp(&mut output, &bitmap).unwrap();

        assert_eq!(&output[0..2], b"BM");
        assert_eq!(le_u16(&output[28..30]), 1);
        assert_eq!(le_u32(&output[10..14]), 62);

        let pixels = &output[62..];

        assert_eq!(pixels[0], 0b0101_0000);
        assert_eq!(pixels[4], 0b1010_0000);
    }

    #[test]
    fn write_gray_bmp_uses_8_bit_header() {
        let gray = GrayImage::from_fn(2, 1, |x, _| Luma([if x == 0 { 16 } else { 240 }]));
        let mut output = Vec::new();

        write_gray8_bmp(&mut output, 2, 1, &gray).unwrap();

        assert_eq!(&output[0..2], b"BM");
        assert_eq!(le_u16(&output[28..30]), 8);
        assert_eq!(le_u32(&output[10..14]), 14 + 40 + 256 * 4);
    }

    #[test]
    fn write_rgb_bmp_uses_24_bit_bgr_rows() {
        let rgba = RgbaImage::from_fn(1, 1, |_, _| Rgba([0x11, 0x22, 0x33, 0xFF]));
        let mut output = Vec::new();

        write_rgb24_bmp(&mut output, 1, 1, &rgba).unwrap();

        assert_eq!(&output[0..2], b"BM");
        assert_eq!(le_u16(&output[28..30]), 24);
        assert_eq!(&output[54..57], &[0x33, 0x22, 0x11]);
    }

    #[test]
    fn edited_rgb_payload_writes_edited_pixel_as_bmp() {
        let payload = EditedImagePayload {
            width: 1,
            height: 1,
            output_mode: String::from("rgb24"),
            rgba: vec![0x12, 0x34, 0x56, 0xFF],
        };
        let rendered = payload.try_into_rendered_image().unwrap();
        let mut output = Vec::new();

        rendered.write_bmp(&mut output).unwrap();

        assert_eq!(le_u16(&output[28..30]), 24);
        assert_eq!(&output[54..57], &[0x56, 0x34, 0x12]);
    }

    #[test]
    fn read_source_image_accepts_png_input() {
        let path =
            std::env::temp_dir().join(format!("embedded_bmp_png_input_{}.png", std::process::id()));
        let rgba = RgbaImage::from_fn(2, 1, |x, _| {
            if x == 0 {
                Rgba([255, 0, 0, 255])
            } else {
                Rgba([0, 0, 255, 255])
            }
        });

        rgba.save_with_format(&path, ImageFormat::Png).unwrap();

        let source = read_source_image(&path).unwrap();

        assert_eq!((source.width(), source.height()), (2, 1));

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn default_output_paths_add_suffixes() {
        let path = PathBuf::from("assets/logo.png");

        assert_eq!(
            default_bmp_output_path(&path),
            PathBuf::from("assets/logo-converted.bmp")
        );
    }

    fn le_u16(bytes: &[u8]) -> u16 {
        u16::from_le_bytes(bytes.try_into().unwrap())
    }

    fn le_u32(bytes: &[u8]) -> u32 {
        u32::from_le_bytes(bytes.try_into().unwrap())
    }
}
