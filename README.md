# 映刻 0.2.0 · Linux 本地测试版

Rust、原版 Rune、libmpv 和 SQLite。直接启动即可搜索、追剧和选集。打开详情时，映刻自动获取同一部剧的分集，按集号展示。**《家里家外》首集已在映刻内验证播放、拖动和续看。当时官网只列出前三集，其中只有首集提供可直接播放的公开资源。** 本版已加入红果 App 匿名设备来源和受保护 CENC 视频播放：H.264/HEVC 经本地回环代理边解密边播放，ByteVC2 通过补丁版 FFmpeg sidecar 转码；真实在线接口和正片仍取决于有效网络、设备和内容访问条件。

- 可直接打开[离线报告](docs/REPORT.html)或[Markdown 版](docs/REPORT.md)，了解[各来源的实际覆盖](docs/SOURCES.md)。
- 接入自己的授权内容请看[接入手册](docs/INTEGRATION.md)和 [OpenAPI 文件](docs/business.openapi.json)。源码和联调包内有本机样片服务与检查工具。
- 映刻只播放在线剧集，支持红果和已配置的授权剧集服务。运行和编译客户端均无需 Go 或 Node.js。

## 先试播

在 Linux x86_64 测试包解压目录或工程的 `dist/` 目录运行。首选 Arch、Wayland、Vulkan 和支持 DMA-BUF 的驱动。需要系统的 libmpv、libcrypto-awslc、libgcc 和中文字体。本机测试使用 mpv 0.42.0。在播放受限时手动转到官网需要 xdg-open。

```sh
./yingke --show 7481108346636864536 --episode 1
./yingke --show 7481108346636864536 --continue
./yingke --show 7481108346636864536
```

静音试播使用 `--null-audio`，关闭后重新启动即可使用正常音频输出。独立单文件版内置同版本的播放进程，首次播放会写到 `$XDG_CACHE_HOME/yingke/bin`，不下载组件。若缓存分区带有 noexec，请使用压缩包中成对的 `yingke` 和 `yingke-mpv`，两者需位于同一目录。两种发行方式均依赖本机运行库。

## 从发现到播放

1. 在「发现」「分类」「排行榜」打开剧目，点「追剧」加入本机列表。「剧星榜」可按性别筛选演员，点头像可看作品。来源与覆盖范围见 [接口记录](docs/SOURCES.md)。
2. 按 Ctrl + K 输入片名、演员或题材，按回车或点「搜索」提交。输入、停顿、清空都保留当前页面，不触发查询。输入框为空时可以点选最近搜索。也能粘贴官网详情页、播放页或完整剧集 ID 后提交。全站搜索受限时，界面会标出实际匹配范围。
3. 详情页展示已取得的分集，缺集时可点「重新加载」。浏览详情不会请求播放地址。选中分集后，映刻会向当前来源请求播放地址和弹幕。
4. 按 I 查看实际解码器、导入路径、丢帧等信息。若嵌入失败，客户端会尝试独立窗口。也可用 `--window` 直接启动。通过 `--hwdec auto|vulkan|nvdec|vaapi|no` 指定本次偏好。实际是否硬解以播放信息为准。

同一播放页内切集会复用播放进程。开启自动连播后，播放到 70% 或剩余 30 秒时，映刻会提前准备紧邻的下一集在线片源。关闭连播、改选其他集或离开播放页时会取消预加载。预加载不会提前播放、加载弹幕或写入观看进度。

## 接入业务服务

默认无需配置。已有授权服务时，用 `--api-only ROOT` 只用指定来源，或用 `--api ROOT` 保留官网与服务的组合路由。ROOT 是服务根地址，不带末尾的 `/api`，不要放账号、口令、查询串或临时凭据。这两个选项使用不同的本地资料目录，重启续看时请保持地址和模式一致。

直接运行 `./yingke` 就会启用内置红果服务。发现和搜索先查官网，分类、热播榜和剧星榜使用 App。进入详情时，映刻会自动检查分集是否齐全，必要时查询同一部剧的 App 目录。能看到集号不代表本集一定可播。详见[请求优先级对照](docs/SOURCES.md#请求优先级对照)。

首次请求 App 数据时会执行匿名设备注册，设备身份与 Cookie 保存在 `$XDG_DATA_HOME/yingke/app/device.json`（权限 0600），不写入目录缓存或观看记录。ByteVC2 兜底需要单独的补丁版 FFmpeg：

```sh
bash scripts/build-bytevc2.sh
# 生成 build/bytevc2/x64/yingke-bvc2-ffmpeg，放到 yingke 同目录或设置 YINGKE_BVC2_FFMPEG
```

该转码器由 `vendor/bytevc2` 补丁构建，使用 GPLv3 配置，随发行包分发时需同时提供对应源码与许可声明。

联调包解压后可直接运行以下两条命令。源码目录先运行 `scripts/release`。第一条执行无图形界面的本地检查，第二条在你的桌面打开静音样片。两条命令均无需连接红果。

```sh
./scripts/integration test
./scripts/integration demo
```

## 快捷键

| 操作 | 快捷键 |
| --- | --- |
| 搜索、设置 | Ctrl + K、Ctrl + 逗号 |
| 暂停或继续 | 空格、K |
| 后退或前进 5 秒 | ←、→ |
| 上一集、下一集 | P、N |
| 调节音量、静音 | ↑ 或 ↓、M |
| 减速、加速 | [、] |
| 回到片头、弹幕、播放信息 | 0、D、I |
| 全屏、退出面板或返回 | F11 或 F、Esc |
| 快捷键帮助 | ? |

## 数据与故障定位

- 内置服务使用 `~/.local/share/yingke/library.sqlite3`。目录和图片缓存在 `~/.cache/yingke/catalogue-v3/mixed/`。支持 XDG_DATA_HOME 和 XDG_CACHE_HOME。清理缓存不会删除追剧、进度、搜索记录和偏好。
- 续看按剧 ID 和实际集号保存。同一集换了视频编号也会接着上次的时间播放。目标集缺失时停在选集页。升级时会移除旧版导入的本地剧目及其追剧和进度记录，原始媒体文件不受影响。
- 使用 `--history` 直达观看历史，使用 `--paused` 暂停起播。网络错误可在页面重试。
- 可设 `YINGKE_METRICS=1` 启用播放统计。未默认启用。报告时请只分享去掉私人路径、查询参数及用户数据的片段。
- 设计有 8 套主题，颜色由 `assets/themes.json` 的 45 个语义色驱动，跟随系统时切换同一组明暗配色。

## 从源码构建

使用 rustup 准备 `rust-toolchain.toml` 指定的 Rust 及 rustfmt、clippy。需要编译工具链、pkg-config、Git、系统 libmpv、Wayland、Vulkan 和字体库。首次构建需要访问锁定的 Git 源和 Rust 注册表。打包使用 Python 3、GNU tar、zstd、binutils 和 desktop-file-utils。

```sh
scripts/release
./scripts/integration test
./dist/yingke --show 7481108346636864536 --episode 1 --null-audio
scripts/package
```

源码打包步骤会在 `dist/` 下输出单文件、Linux 压缩包、联调包、源码包、校验文件和使用归档摘要的 PKGBUILD。在该目录执行 `makepkg` 可从本地 Linux 包生成 Arch 包。无需安装即可测试。Arch 包装好后也可直接运行 `yingke`。详见 [验证记录](docs/REPORT.md)、[复现步骤](docs/TESTING.md) 和 [依赖说明](licenses/README.md)。
