use eframe::egui;
use image::imageops::{self, FilterType};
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
        return run_editor(EditorLaunchOptions::default());
    }

    if is_help_flag(&args[0]) {
        print_help();
        return Ok(());
    }

    let command = if args[0].starts_with('-') {
        String::from("edit")
    } else {
        args.remove(0)
    };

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
                "wrote {} ({}x{}, {} raw bytes)",
                options.output.display(),
                bitmap.width,
                bitmap.height,
                bitmap.data.len()
            );
        }
        "raw" => {
            if args.iter().any(|arg| is_help_flag(arg)) {
                print_raw_help();
                return Ok(());
            }

            let options = parse_raw_options(&args)?;
            let bitmap = load_binary_bitmap(&options.common)?;
            let stdout = io::stdout();
            let mut stdout = stdout.lock();

            write_raw_constants(&mut stdout, &bitmap, &options.const_name)?;
        }
        "edit" | "preview" => {
            if args.iter().any(|arg| is_help_flag(arg)) {
                print_edit_help();
                return Ok(());
            }

            run_editor(parse_editor_options(&args)?)?;
        }
        other => {
            return Err(invalid_input(format!(
                "unknown command `{other}`; expected edit, convert, or raw"
            )));
        }
    }

    Ok(())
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
            .ok_or_else(|| invalid_input("missing required --input <BMP>"))?;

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

#[derive(Clone, Debug)]
struct RawOptions {
    common: CommonOptions,
    const_name: String,
}

#[derive(Clone, Debug)]
struct EditorLaunchOptions {
    input: Option<PathBuf>,
    output: Option<PathBuf>,
    raw_output: Option<PathBuf>,
    const_name: String,
    width: Option<u32>,
    height: Option<u32>,
    threshold: u8,
    invert: bool,
    filter: FilterType,
    zoom: f32,
}

impl Default for EditorLaunchOptions {
    fn default() -> Self {
        Self {
            input: None,
            output: None,
            raw_output: None,
            const_name: String::from("IMAGE"),
            width: None,
            height: None,
            threshold: 128,
            invert: false,
            filter: FilterType::Nearest,
            zoom: 4.0,
        }
    }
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

fn parse_raw_options(args: &[String]) -> AppResult<RawOptions> {
    let mut common = CommonOptionsBuilder::default();
    let mut const_name = String::from("IMAGE");
    let mut index = 0;

    while index < args.len() {
        if parse_common_option(args, &mut index, &mut common)? {
            continue;
        }

        match args[index].as_str() {
            "--const-name" => {
                index += 1;
                const_name = required_value(args, index, "--const-name")?.to_string();
                validate_const_name(&const_name)?;
                index += 1;
            }
            flag => return Err(invalid_input(format!("unknown raw option `{flag}`"))),
        }
    }

    Ok(RawOptions {
        common: common.finish()?,
        const_name,
    })
}

fn parse_editor_options(args: &[String]) -> AppResult<EditorLaunchOptions> {
    let mut common = CommonOptionsBuilder::default();
    let mut options = EditorLaunchOptions::default();
    let mut index = 0;

    while index < args.len() {
        if parse_common_option(args, &mut index, &mut common)? {
            continue;
        }

        match args[index].as_str() {
            "--output" | "-o" => {
                index += 1;
                options.output = Some(PathBuf::from(required_value(args, index, "--output")?));
                index += 1;
            }
            "--raw-output" => {
                index += 1;
                options.raw_output =
                    Some(PathBuf::from(required_value(args, index, "--raw-output")?));
                index += 1;
            }
            "--const-name" => {
                index += 1;
                options.const_name = required_value(args, index, "--const-name")?.to_string();
                validate_const_name(&options.const_name)?;
                index += 1;
            }
            "--zoom" => {
                index += 1;
                options.zoom = parse_f32(required_value(args, index, "--zoom")?, "--zoom")?;

                if options.zoom <= 0.0 {
                    return Err(invalid_input("--zoom must be greater than 0"));
                }

                index += 1;
            }
            flag => return Err(invalid_input(format!("unknown edit option `{flag}`"))),
        }
    }

    options.input = common.input;
    options.width = common.width;
    options.height = common.height;
    options.threshold = common.threshold;
    options.invert = common.invert;
    options.filter = common.filter;

    Ok(options)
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

fn parse_f32(value: &str, flag: &str) -> AppResult<f32> {
    value
        .parse::<f32>()
        .map_err(|_| invalid_input(format!("{flag} requires a number")))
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

fn validate_const_name(name: &str) -> AppResult<()> {
    let mut chars = name.chars();
    let first = chars
        .next()
        .ok_or_else(|| invalid_input("--const-name cannot be empty"))?;

    if !(first == '_' || first.is_ascii_alphabetic()) {
        return Err(invalid_input(
            "--const-name must start with an ASCII letter or underscore",
        ));
    }

    if chars.any(|ch| !(ch == '_' || ch.is_ascii_alphanumeric())) {
        return Err(invalid_input(
            "--const-name can only contain ASCII letters, numbers, and underscores",
        ));
    }

    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct BinaryBitmap {
    width: u32,
    height: u32,
    bytes_per_row: usize,
    data: Vec<u8>,
}

impl BinaryBitmap {
    fn from_gray(image: &image::GrayImage, threshold: u8, invert: bool) -> Self {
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
}

#[derive(Clone)]
struct SourceImage {
    path: PathBuf,
    gray: image::GrayImage,
}

impl SourceImage {
    fn width(&self) -> u32 {
        self.gray.width()
    }

    fn height(&self) -> u32 {
        self.gray.height()
    }
}

fn read_source_image(path: &Path) -> AppResult<SourceImage> {
    let gray = image::open(path)?.to_luma8();

    if gray.width() == 0 || gray.height() == 0 {
        return Err(invalid_input("source image has zero width or height"));
    }

    Ok(SourceImage {
        path: path.to_path_buf(),
        gray,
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
        &source.gray,
        width,
        height,
        options.threshold,
        options.invert,
        options.filter,
    ))
}

fn build_binary_bitmap(
    gray: &image::GrayImage,
    width: u32,
    height: u32,
    threshold: u8,
    invert: bool,
    filter: FilterType,
) -> BinaryBitmap {
    let gray = if width == gray.width() && height == gray.height() {
        gray.clone()
    } else {
        imageops::resize(gray, width, height, filter)
    };

    BinaryBitmap::from_gray(&gray, threshold, invert)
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

    if width > i32::MAX as u32 || height > i32::MAX as u32 {
        return Err(io_invalid(
            "BMP dimensions must fit in signed 32-bit fields",
        ));
    }

    let bmp_row_bytes = bmp_row_bytes(width)?;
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

    write_u32(writer, 40)?;
    write_i32(writer, width as i32)?;
    write_i32(writer, height as i32)?;
    write_u16(writer, 1)?;
    write_u16(writer, 1)?;
    write_u32(writer, 0)?;
    write_u32(writer, image_size)?;
    write_i32(writer, 2_835)?;
    write_i32(writer, 2_835)?;
    write_u32(writer, 2)?;
    write_u32(writer, 2)?;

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

fn write_raw_constants<W: Write>(
    writer: &mut W,
    bitmap: &BinaryBitmap,
    const_name: &str,
) -> io::Result<()> {
    writeln!(
        writer,
        "pub const {const_name}_WIDTH: u32 = {};",
        bitmap.width
    )?;
    writeln!(
        writer,
        "pub const {const_name}_HEIGHT: u32 = {};",
        bitmap.height
    )?;
    writeln!(writer, "pub const {const_name}_DATA: &[u8] = &[")?;

    for chunk in bitmap.data.chunks(12) {
        write!(writer, "    ")?;

        for byte in chunk {
            write!(writer, "0x{byte:02X}, ")?;
        }

        writeln!(writer)?;
    }

    writeln!(writer, "];")?;
    writeln!(
        writer,
        "pub const {const_name}_RAW: ::embedded_graphics::image::ImageRaw<'static, ::embedded_graphics::pixelcolor::BinaryColor> ="
    )?;
    writeln!(
        writer,
        "    ::embedded_graphics::image::ImageRaw::<::embedded_graphics::pixelcolor::BinaryColor>::new({const_name}_DATA, {const_name}_WIDTH);"
    )?;

    Ok(())
}

fn run_editor(options: EditorLaunchOptions) -> AppResult<()> {
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1120.0, 760.0])
            .with_min_inner_size([860.0, 560.0]),
        ..Default::default()
    };

    eframe::run_native(
        "embedded-bmp editor",
        native_options,
        Box::new(move |_creation_context| Ok(Box::new(EditorApp::new(options)))),
    )
    .map_err(|error| invalid_input(format!("failed to start egui editor: {error}")))
}

struct EditorApp {
    input_path: String,
    output_path: String,
    raw_output_path: String,
    const_name: String,
    width: u32,
    height: u32,
    keep_aspect: bool,
    threshold: u8,
    invert: bool,
    filter: FilterType,
    zoom: f32,
    source: Option<SourceImage>,
    bitmap: Option<BinaryBitmap>,
    texture: Option<egui::TextureHandle>,
    dirty: bool,
    status: String,
    error: Option<String>,
}

impl EditorApp {
    fn new(options: EditorLaunchOptions) -> Self {
        let mut app = Self {
            input_path: options
                .input
                .as_ref()
                .map(path_to_string)
                .unwrap_or_default(),
            output_path: options
                .output
                .as_ref()
                .map(path_to_string)
                .unwrap_or_default(),
            raw_output_path: options
                .raw_output
                .as_ref()
                .map(path_to_string)
                .unwrap_or_default(),
            const_name: options.const_name,
            width: options.width.unwrap_or(128),
            height: options.height.unwrap_or(64),
            keep_aspect: true,
            threshold: options.threshold,
            invert: options.invert,
            filter: options.filter,
            zoom: options.zoom.clamp(1.0, 32.0),
            source: None,
            bitmap: None,
            texture: None,
            dirty: true,
            status: String::from("Enter a BMP path and load it."),
            error: None,
        };

        if !app.input_path.trim().is_empty() {
            app.load_current_input_with_initial_size(options.width, options.height);
        }

        app
    }

    fn load_current_input_with_initial_size(
        &mut self,
        requested_width: Option<u32>,
        requested_height: Option<u32>,
    ) {
        let path = PathBuf::from(self.input_path.trim());

        match read_source_image(&path).and_then(|source| {
            let (width, height) = target_dimensions(
                source.width(),
                source.height(),
                requested_width,
                requested_height,
            )?;

            Ok((source, width, height))
        }) {
            Ok((source, width, height)) => {
                self.width = width.clamp(1, MAX_EDITOR_DIMENSION);
                self.height = height.clamp(1, MAX_EDITOR_DIMENSION);
                self.set_source(source);
            }
            Err(error) => self.set_error(format!("failed to load BMP: {error}")),
        }
    }

    fn load_current_input(&mut self) {
        let path = PathBuf::from(self.input_path.trim());

        match read_source_image(&path) {
            Ok(source) => {
                if self.source.is_none() {
                    self.width = source.width().min(MAX_EDITOR_DIMENSION);
                    self.height = source.height().min(MAX_EDITOR_DIMENSION);
                }

                self.set_source(source);
            }
            Err(error) => self.set_error(format!("failed to load BMP: {error}")),
        }
    }

    fn set_source(&mut self, source: SourceImage) {
        if self.output_path.trim().is_empty() {
            self.output_path = path_to_string(&default_bmp_output_path(&source.path));
        }

        if self.raw_output_path.trim().is_empty() {
            self.raw_output_path = path_to_string(&default_raw_output_path(&source.path));
        }

        self.status = format!(
            "loaded {} ({}x{})",
            source.path.display(),
            source.width(),
            source.height()
        );
        self.error = None;
        self.source = Some(source);
        self.mark_dirty();
    }

    fn mark_dirty(&mut self) {
        self.dirty = true;
        self.texture = None;
    }

    fn ensure_bitmap(&mut self) {
        if !self.dirty {
            return;
        }

        self.width = self.width.clamp(1, MAX_EDITOR_DIMENSION);
        self.height = self.height.clamp(1, MAX_EDITOR_DIMENSION);

        self.bitmap = self.source.as_ref().map(|source| {
            build_binary_bitmap(
                &source.gray,
                self.width,
                self.height,
                self.threshold,
                self.invert,
                self.filter,
            )
        });
        self.texture = None;
        self.dirty = false;
    }

    fn save_bmp(&mut self) {
        self.ensure_bitmap();

        let Some(bitmap) = self.bitmap.clone() else {
            self.set_error("load a BMP before saving");
            return;
        };

        let path_text = self.output_path.trim();

        if path_text.is_empty() {
            self.set_error("set an output BMP path before saving");
            return;
        }

        let path = PathBuf::from(path_text);

        match File::create(&path).and_then(|mut file| write_1bpp_bmp(&mut file, &bitmap)) {
            Ok(()) => {
                self.status = format!("saved {}", path.display());
                self.error = None;
            }
            Err(error) => self.set_error(format!("failed to save BMP: {error}")),
        }
    }

    fn export_raw_constants(&mut self) {
        self.ensure_bitmap();

        let Some(bitmap) = self.bitmap.clone() else {
            self.set_error("load a BMP before exporting raw constants");
            return;
        };

        if let Err(error) = validate_const_name(&self.const_name) {
            self.set_error(error.to_string());
            return;
        }

        let path_text = self.raw_output_path.trim();

        if path_text.is_empty() {
            self.set_error("set a Rust output path before exporting");
            return;
        }

        let path = PathBuf::from(path_text);

        match File::create(&path)
            .and_then(|mut file| write_raw_constants(&mut file, &bitmap, &self.const_name))
        {
            Ok(()) => {
                self.status = format!("exported {}", path.display());
                self.error = None;
            }
            Err(error) => self.set_error(format!("failed to export raw constants: {error}")),
        }
    }

    fn set_error(&mut self, message: impl Into<String>) {
        self.error = Some(message.into());
    }

    fn resize_height_for_width(&self, new_width: u32, old_width: u32, old_height: u32) -> u32 {
        if let Some(source) = &self.source {
            scale_dimension(source.height(), new_width, source.width(), "--width")
                .unwrap_or(old_height)
                .clamp(1, MAX_EDITOR_DIMENSION)
        } else {
            scale_dimension(old_height, new_width, old_width.max(1), "--width")
                .unwrap_or(old_height)
                .clamp(1, MAX_EDITOR_DIMENSION)
        }
    }

    fn resize_width_for_height(&self, new_height: u32, old_width: u32, old_height: u32) -> u32 {
        if let Some(source) = &self.source {
            scale_dimension(source.width(), new_height, source.height(), "--height")
                .unwrap_or(old_width)
                .clamp(1, MAX_EDITOR_DIMENSION)
        } else {
            scale_dimension(old_width, new_height, old_height.max(1), "--height")
                .unwrap_or(old_width)
                .clamp(1, MAX_EDITOR_DIMENSION)
        }
    }

    fn controls_ui(&mut self, ui: &mut egui::Ui) {
        ui.heading("embedded-bmp");
        ui.add_space(8.0);

        ui.label("Input BMP");
        ui.text_edit_singleline(&mut self.input_path);

        if ui.button("Load / Reload").clicked() {
            self.load_current_input();
        }

        if let Some(source) = &self.source {
            let source_width = source.width();
            let source_height = source.height();

            ui.label(format!("Source: {source_width}x{source_height}"));

            if ui.button("Use source size").clicked() {
                self.width = source_width.min(MAX_EDITOR_DIMENSION);
                self.height = source_height.min(MAX_EDITOR_DIMENSION);
                self.mark_dirty();
            }
        }

        ui.separator();
        ui.heading("Edit");

        let old_width = self.width;
        let old_height = self.height;

        ui.horizontal(|ui| {
            ui.label("Width");
            let changed = ui
                .add(
                    egui::DragValue::new(&mut self.width)
                        .range(1..=MAX_EDITOR_DIMENSION)
                        .speed(1),
                )
                .changed();

            if changed {
                self.width = self.width.clamp(1, MAX_EDITOR_DIMENSION);

                if self.keep_aspect {
                    self.height = self.resize_height_for_width(self.width, old_width, old_height);
                }

                self.mark_dirty();
            }
        });

        ui.horizontal(|ui| {
            ui.label("Height");
            let changed = ui
                .add(
                    egui::DragValue::new(&mut self.height)
                        .range(1..=MAX_EDITOR_DIMENSION)
                        .speed(1),
                )
                .changed();

            if changed {
                self.height = self.height.clamp(1, MAX_EDITOR_DIMENSION);

                if self.keep_aspect {
                    self.width = self.resize_width_for_height(self.height, old_width, old_height);
                }

                self.mark_dirty();
            }
        });

        ui.checkbox(&mut self.keep_aspect, "Keep aspect ratio");

        let mut threshold = u32::from(self.threshold);

        if ui
            .add(egui::Slider::new(&mut threshold, 0..=255).text("Threshold"))
            .changed()
        {
            self.threshold = threshold as u8;
            self.mark_dirty();
        }

        if ui.checkbox(&mut self.invert, "Invert").changed() {
            self.mark_dirty();
        }

        let old_filter = self.filter;

        egui::ComboBox::from_label("Resize filter")
            .selected_text(filter_name(self.filter))
            .show_ui(ui, |ui| {
                for filter in [
                    FilterType::Nearest,
                    FilterType::Triangle,
                    FilterType::CatmullRom,
                    FilterType::Gaussian,
                    FilterType::Lanczos3,
                ] {
                    ui.selectable_value(&mut self.filter, filter, filter_name(filter));
                }
            });

        if self.filter != old_filter {
            self.mark_dirty();
        }

        ui.add(egui::Slider::new(&mut self.zoom, 1.0..=32.0).text("Preview zoom"));

        ui.separator();
        ui.heading("Save");

        ui.label("1bpp BMP output");
        ui.text_edit_singleline(&mut self.output_path);

        if ui.button("Save 1bpp BMP").clicked() {
            self.save_bmp();
        }

        ui.add_space(8.0);
        ui.label("Rust raw constants output");
        ui.text_edit_singleline(&mut self.raw_output_path);
        ui.label("Const name");
        ui.text_edit_singleline(&mut self.const_name);

        if ui.button("Export ImageRaw constants").clicked() {
            self.export_raw_constants();
        }

        ui.separator();

        if let Some(bitmap) = &self.bitmap {
            ui.label(format!(
                "Output: {}x{}, {} raw bytes",
                bitmap.width,
                bitmap.height,
                bitmap.data.len()
            ));
        }

        ui.label(&self.status);

        if let Some(error) = &self.error {
            ui.colored_label(egui::Color32::from_rgb(210, 48, 48), error);
        }
    }

    fn preview_ui(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        self.ensure_bitmap();

        let Some(bitmap) = &self.bitmap else {
            ui.centered_and_justified(|ui| {
                ui.label("Load a BMP to edit it.");
            });
            return;
        };

        let texture = self.texture.get_or_insert_with(|| {
            ctx.load_texture(
                "binary-preview",
                bitmap_to_color_image(bitmap),
                egui::TextureOptions::NEAREST,
            )
        });
        let size = texture.size_vec2() * self.zoom;

        egui::ScrollArea::both()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add(
                    egui::Image::new((texture.id(), texture.size_vec2())).fit_to_exact_size(size),
                );
            });
    }
}

impl eframe::App for EditorApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::SidePanel::left("controls")
            .resizable(false)
            .default_width(320.0)
            .show(ctx, |ui| self.controls_ui(ui));

        egui::CentralPanel::default().show(ctx, |ui| self.preview_ui(ctx, ui));
    }
}

fn bitmap_to_color_image(bitmap: &BinaryBitmap) -> egui::ColorImage {
    let mut pixels = Vec::with_capacity(bitmap.width as usize * bitmap.height as usize);

    for y in 0..bitmap.height {
        for x in 0..bitmap.width {
            pixels.push(if bitmap.is_on(x, y) {
                egui::Color32::WHITE
            } else {
                egui::Color32::BLACK
            });
        }
    }

    egui::ColorImage {
        size: [bitmap.width as usize, bitmap.height as usize],
        pixels,
    }
}

fn default_bmp_output_path(input: &Path) -> PathBuf {
    with_file_suffix(input, "-1bpp", "bmp")
}

fn default_raw_output_path(input: &Path) -> PathBuf {
    with_file_suffix(input, "-raw", "rs")
}

fn with_file_suffix(input: &Path, suffix: &str, extension: &str) -> PathBuf {
    let parent = input.parent().unwrap_or_else(|| Path::new(""));
    let stem = input
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("image");

    parent.join(format!("{stem}{suffix}.{extension}"))
}

fn path_to_string(path: &PathBuf) -> String {
    path.to_string_lossy().into_owned()
}

fn filter_name(filter: FilterType) -> &'static str {
    match filter {
        FilterType::Nearest => "Nearest",
        FilterType::Triangle => "Triangle",
        FilterType::CatmullRom => "CatmullRom",
        FilterType::Gaussian => "Gaussian",
        FilterType::Lanczos3 => "Lanczos3",
    }
}

fn bmp_row_bytes(width: u32) -> io::Result<usize> {
    let row_bytes = (width as usize).div_ceil(32);

    row_bytes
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
  embedded-bmp-simulator edit [--input in.bmp] [options]
  embedded-bmp-simulator convert --input in.bmp --output out.bmp [options]
  embedded-bmp-simulator raw --input in.bmp [options]

COMMANDS:
  edit      Open the egui BMP editor. This is the default command.
  convert   Convert a BMP to a real 1bpp BMP from the command line.
  raw       Print Rust ImageRaw constants for embedded-graphics.

COMMON OPTIONS:
  -i, --input <BMP>          Input BMP path.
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
  embedded-bmp-simulator convert --input in.bmp --output out.bmp [options]

EXAMPLE:
  embedded-bmp-simulator convert -i logo.bmp -o logo-1bpp.bmp --size 128x64 --threshold 180
"#
    );
}

fn print_raw_help() {
    println!(
        r#"USAGE:
  embedded-bmp-simulator raw --input in.bmp [options] [--const-name IMAGE]

EXAMPLE:
  embedded-bmp-simulator raw -i logo.bmp --width 128 --const-name LOGO
"#
    );
}

fn print_edit_help() {
    println!(
        r#"USAGE:
  embedded-bmp-simulator edit [--input in.bmp] [options]

EXAMPLE:
  embedded-bmp-simulator edit -i logo.bmp --size 128x64 --threshold 180 --output logo-1bpp.bmp

EDIT OPTIONS:
  -o, --output <BMP>       Initial 1bpp BMP save path.
      --raw-output <RS>    Initial Rust constants export path.
      --const-name <NAME>  Initial Rust constant prefix. Default: IMAGE.
      --zoom <N>           Initial preview zoom. Default: 4.
"#
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{GrayImage, Luma};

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
    fn default_output_paths_add_suffixes() {
        let path = PathBuf::from("assets/logo.bmp");

        assert_eq!(
            default_bmp_output_path(&path),
            PathBuf::from("assets/logo-1bpp.bmp")
        );
        assert_eq!(
            default_raw_output_path(&path),
            PathBuf::from("assets/logo-raw.rs")
        );
    }

    fn le_u16(bytes: &[u8]) -> u16 {
        u16::from_le_bytes(bytes.try_into().unwrap())
    }

    fn le_u32(bytes: &[u8]) -> u32 {
        u32::from_le_bytes(bytes.try_into().unwrap())
    }
}
