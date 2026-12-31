# 映刻 · Yingke

**Linux 原生红果短剧客户端**，基于 Rust、Rune 和 libmpv。

- 按剧名、演员或题材找剧，也可以直接粘贴红果链接。
- 支持硬件解码、倍速播放、弹幕和自动连播。追剧进度保存在本地，下次接着看。
- 按 `W` 切换小窗。映刻会分别记住横屏和竖屏视频的小窗尺寸。
- 窗口隐藏到托盘后，仍可用系统媒体控件（MPRIS）暂停或切集。

## 界面预览

[![《弹幕大逃杀》第 1 集播放画面，显示弹幕和选集侧栏][player]][player]

| 发现 · Catppuccin Latte | 详情 · Catppuccin Macchiato |
| :---: | :---: |
| [![首页推荐与正在热播的短剧][discover]][discover] | [![《弹幕大逃杀》的简介、选集和相关推荐][detail]][detail] |

[player]: docs/screenshots/player.webp
[discover]: docs/screenshots/discover.webp
[detail]: docs/screenshots/detail.webp

## 源码构建

安装 rustup、Git、C 编译器、pkg-config 和 libmpv、Wayland、Vulkan、Fontconfig 的开发包，然后在仓库根目录构建并启动映刻。

```sh
cargo build --locked --release --workspace --bins
./target/release/yingke
```

内嵌播放需要 Wayland、Vulkan 和支持 DMA-BUF 的驱动。使用独立窗口可运行 `./target/release/yingke --window`。

<details>
<summary>安装支持 ByteVC2 转码的 FFmpeg（可选）</summary>

将组件包中的 `yingke-bvc2-ffmpeg` 与 `yingke` 放在同一目录即可。Linux x86_64 下也可从源码安装，另需 `curl`、`make`、`patch` 和 `zstd`。

```sh
cargo xtask bytevc2
install -m755 build/bytevc2/x64/yingke-bvc2-ffmpeg target/release/
```

</details>

[GPL-3.0-only](LICENSE) · [第三方许可](licenses/README.md)
