# embedded-bmp

这个 workspace 包含两个 crate：

- `embedded-bmp-macros`：过程宏 crate，把 BMP 文件在编译期转成 `embedded_graphics::image::ImageRaw<BinaryColor>`。
- `embedded-bmp-simulator`：基于 egui 的 BMP 编辑/转换工具，可调整尺寸、阈值、反色、缩放滤镜，实时预览二值化结果，并保存为真正的 1bpp BMP 或导出 Rust `ImageRaw` 常量。

## 过程宏

```rust
use embedded_bmp_macros::bmp_image_raw;
use embedded_graphics::{image::Image, prelude::*};

let raw = bmp_image_raw!("assets/logo.bmp", threshold = 128, invert = false);
Image::new(&raw, Point::zero()).draw(&mut display)?;
```

路径相对调用宏的 crate 的 `Cargo.toml` 所在目录解析。生成的数据按 `ImageRaw::<BinaryColor>::new(DATA, width)` 需要的 1bpp、行字节补齐、MSB-first 格式打包。

## egui 编辑器

直接打开编辑器：

```powershell
cargo run -p embedded-bmp-simulator
```

带初始输入和参数打开：

```powershell
cargo run -p embedded-bmp-simulator -- edit -i logo.bmp --size 128x64 --threshold 180 -o logo-1bpp.bmp
```

编辑器支持：

- 输入 BMP 路径并加载/重新加载。
- 修改输出宽高，可保持原图宽高比。
- 调整二值化阈值、反色、缩放滤镜和预览倍率。
- 保存当前编辑结果为真正的 1bpp BMP。
- 导出当前编辑结果为 Rust `ImageRaw<BinaryColor>` 常量。

## 命令行转换

写出 1bpp BMP：

```powershell
cargo run -p embedded-bmp-simulator -- convert -i logo.bmp -o logo-1bpp.bmp --size 128x64 --threshold 180
```

只指定宽或高时会保持宽高比：

```powershell
cargo run -p embedded-bmp-simulator -- convert -i logo.bmp -o logo-1bpp.bmp --width 128
```

输出可直接用于 `embedded-graphics` 的 Rust 常量：

```powershell
cargo run -p embedded-bmp-simulator -- raw -i logo.bmp --width 128 --const-name LOGO
```

常用参数：

- `--threshold <0-255>`：二值化阈值，默认 `128`。
- `--invert`：反转黑白。
- `--filter <nearest|triangle|catmullrom|gaussian|lanczos3>`：缩放滤镜，默认 `nearest`。
