# embedded-bmp

这个 workspace 包含两个 crate：

- `embedded-bmp-macros`：过程宏 crate，把 BMP 文件在编译期转成 `embedded_graphics::image::ImageRaw<BinaryColor>`。
- `embedded-bmp-simulator`：基于 Tauri 2 的图片转 BMP 上位机，可打开 BMP/PNG/JPEG/GIF/TIFF/WebP/TGA/ICO/PNM 等常见图片，支持拖拽打开、尺寸变换、多色/灰度/黑白 BMP 输出、画笔编辑和实时预览，并保存为 BMP。

## 过程宏

```rust
use embedded_bmp_macros::bmp_image_raw;
use embedded_graphics::{image::Image, prelude::*};

let raw = bmp_image_raw!("assets/logo.bmp", threshold = 128, invert = false);
Image::new(&raw, Point::zero()).draw(&mut display)?;
```

路径相对调用宏的 crate 的 `Cargo.toml` 所在目录解析。生成的数据按 `ImageRaw::<BinaryColor>::new(DATA, width)` 需要的 1bpp、行字节补齐、MSB-first 格式打包。

## Tauri 上位机

打开桌面应用：

```powershell
cargo run -p embedded-bmp-simulator
```

上位机支持：

- 打开或拖拽载入 BMP/PNG/JPEG/GIF/TIFF/WebP/TGA/ICO/PNM 等常见图片。
- 修改输出宽高，可保持原图宽高比。
- 选择 BMP 输出模式：24-bit 彩色、8-bit 灰度、1-bit 黑白。
- 在 1-bit 黑白模式下调整二值化阈值和反色。
- 使用画笔、橡皮、翻转工具编辑当前预览。
- 调整缩放滤镜和预览倍率。
- 保存当前编辑结果为 BMP。

## 命令行转换

命令行转换用于写出 1bpp BMP：

```powershell
cargo run -p embedded-bmp-simulator -- convert -i logo.png -o logo-1bpp.bmp --size 128x64 --threshold 180
```

只指定宽或高时会保持宽高比：

```powershell
cargo run -p embedded-bmp-simulator -- convert -i logo.jpg -o logo-1bpp.bmp --width 128
```

常用参数：

- `--threshold <0-255>`：二值化阈值，默认 `128`。
- `--invert`：反转黑白。
- `--filter <nearest|triangle|catmullrom|gaussian|lanczos3>`：缩放滤镜，默认 `nearest`。
