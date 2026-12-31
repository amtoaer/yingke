# 映刻 · Yingke

**Linux 原生红果短剧客户端**，基于 Rust、Rune 和 libmpv。支持在线追剧、弹幕、连播和续看。

0.2.0 测试版 · [快速开始](#快速开始) · [源码构建](#源码构建)

[![《家里家外》第 1 集播放画面，上方是滚动弹幕，右侧是分组选集和自动连播开关][player]][player]

| 发现 · 浅色 | 详情 · 深色 |
| :---: | :---: |
| [![首页推荐与正在热播的短剧][discover]][discover] | [![《家里家外》的简介、同系列作品和演职人员][detail]][detail] |

[player]: docs/screenshots/player.webp
[discover]: docs/screenshots/discover.webp
[detail]: docs/screenshots/detail.webp

## 快速开始

解压 **Linux x86_64** 标准包，将 `yingke` 和 `yingke-mpv` 保留在同一目录，运行 `./yingke`。映刻直接从[红果官网和 App](docs/SOURCES.md) 获取内容。各集能否播放取决于红果提供的资源和访问权限。

- **运行依赖**　安装 libmpv、libcrypto-awslc、libgcc 和中文字体。测试环境为 Arch Linux 和 mpv 0.42.0。
- **内嵌播放**　需要 Wayland、Vulkan 和支持 DMA-BUF 的驱动。若无法内嵌，可用 `./yingke --window` 尝试独立窗口。

按 `Ctrl + K` 搜索剧名、演员或题材，也可粘贴红果链接或剧集 ID，按回车打开。详情页和播放器的选集规则一致，24 集以内平铺，超过后每 24 集一组。

拖动左侧导航栏的右边缘可以调整宽度。映刻会记住相对默认宽度的调整量，窗口大小变化时，展开的导航栏仍会在 180–248 像素之间自动调整。

在侧栏的「外观主题」中，可从 19 套配色里分别选择浅色和深色模式的主题。默认跟随系统切换，也可以固定使用其中一种模式。

在「设置」的「托盘图标」中，可以选择亮色、暗色或跟随系统。默认跟随系统，在浅色系统中显示黑色图标，在深色系统中显示白色图标。

映刻在同一桌面会话中只运行一个实例。再次启动会唤起原来的主窗口，保留当前页面和播放状态。要更改启动参数，请先退出映刻。

系统托盘可用时，关闭主窗口或按 `Ctrl + W` 会将映刻隐藏到托盘，播放状态保持不变。点击托盘图标可恢复窗口。按 `Ctrl + Q` 或在托盘菜单中选择「退出」可退出映刻。没有可用托盘时，关闭窗口会直接退出。

## 播放控制

映刻通过 MPRIS 接入桌面媒体控件。隐藏到托盘后，仍可查看剧名、集号和进度，控制播放、暂停、切集、定位、音量和倍速。使用 `playerctl` 时，可用 `playerctl -p yingke play-pause` 切换播放状态，用 `playerctl -p yingke next` 播放下一集。

开启自动连播后，进度达到 70% 或剩余 30 秒时会预加载下一集。换集、关闭连播或退出播放页会取消预加载。

内嵌播放时，点击播放器右上角的「小窗播放」或按 `W` 打开小窗。小窗沿用「自动连播」设置。鼠标移入小窗可显示播放控件，移出后隐藏。底部可以拖动进度、播放或暂停、快退或快进 5 秒。空间足够时还会显示音量、倍速和全屏按钮。

拖动画面中央可移动小窗，左键拖动边缘或四角可自由调整宽高。在 niri 中也可以按住 `Mod` 键并用右键拖动。映刻会分别记住横屏和竖屏视频上次调整的小窗大小，下次打开小窗时恢复。视频保持原比例，换集时小窗大小不变。

点击左上角的返回按钮、右键单击画面或按 `W`、`Esc` 可回到主窗口，弹幕恢复原来的设置。点击画面右上角的关闭按钮会同时暂停播放。小窗的位置、置顶和最小化行为由 Wayland 窗口管理器决定。

| 操作 | 快捷键 |
| --- | --- |
| 播放或暂停 | `空格` / `K` |
| 后退或前进 5 秒 | `←` / `→` |
| 上一集 / 下一集 | `P` / `N` |
| 调节音量 / 静音 | `↑` `↓` / `M` |
| 减速 / 加速 | `[` / `]` |
| 弹幕 / 播放信息 | `D` / `I` |
| 切换小窗播放 | `W` |
| 切换全屏 / 返回 | `F` / `Esc` |
| 查看全部快捷键 | `?` |

<details>
<summary>解码与播放排查</summary>

- 按 `I` 查看实际解码器、画面导入方式和丢帧数。`--hwdec` 可选 `auto`、`vulkan`、`nvdec`、`vaapi` 或 `no`。软件解码仍需满足内嵌播放的显示条件。
- **ByteVC2 转码器可选**。将组件包中的 `yingke-bvc2-ffmpeg` 放在主程序旁，也可用 `YINGKE_BVC2_FFMPEG` 指定可执行文件路径。缺少转码器时会跳过 ByteVC2，若清晰度降低，播放器会提示。仅有 ByteVC2 片源时需要安装组件。
- 用 `YINGKE_METRICS=1 ./yingke` 输出播放统计。分享日志前请移除私人路径、查询参数和用户数据。

</details>

<details>
<summary>数据存储与隐私</summary>

- 默认将追剧、进度和偏好保存在 `~/.local/share/yingke/library.sqlite3`，缓存位于 `~/.cache/yingke/`。支持 `XDG_DATA_HOME` 和 `XDG_CACHE_HOME`。
- 首次请求红果 App 数据时会注册匿名设备。设备身份和 Cookie 保存在数据目录下的 `app/device.json`，权限为 `0600`。
- 升级会清除旧版导入的本地剧目及关联记录，原始媒体文件不受影响。

</details>

## 源码构建

用 rustup 安装 `rust-toolchain.toml` 指定的工具链。准备 Git、pkg-config、C 编译器及 libmpv、Wayland、Vulkan 和字体开发库，在仓库根目录执行以下命令。

```sh
cargo build --locked --release --workspace --bins
./target/release/yingke
```

<details>
<summary>可选的 ByteVC2 转码与发行打包</summary>

- 依次执行 `cargo xtask release` 和 `cargo xtask package`，在 `dist/` 生成两个可执行文件、Linux 标准包、源码包、校验文件及 Arch Linux 的 PKGBUILD。打包还需 GNU tar、zstd、binutils 和 desktop-file-utils。
- 在 Linux x86_64 上单独运行 `cargo xtask bytevc2` 可生成转码组件包、对应源码包和校验文件，输出到 `dist/bytevc2/`。构建组件还需 curl、make 和 patch。

</details>

[测试指南](docs/TESTING.md) · [验证记录](docs/REPORT.md)

本项目采用 GPL-3.0-only 许可，详见[依赖与许可声明](licenses/README.md)。
