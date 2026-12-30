# 映刻 0.2.0 · Linux 本地测试版

Rust、原版 Rune、libmpv 和 SQLite。默认使用红果官网的公开目录。**《家里家外》首集已在映刻内验证播放、拖动和续看。官网只列出前三集，本次只有首集提供可直接播放的公开资源。** 本版已加入红果 App 匿名设备来源（`--app` / `--app-only`）和受保护 CENC 视频播放：H.264/HEVC 经本地回环代理边解密边播放，ByteVC2 通过补丁版 FFmpeg sidecar 转码；真实在线接口和正片仍取决于有效网络、设备和内容访问条件。

- 可直接打开[离线报告](docs/REPORT.html)或[Markdown 版](docs/REPORT.md)，了解[各来源的实际覆盖](docs/SOURCES.md)。
- 接入自己的授权内容请看[接入手册](docs/INTEGRATION.md)和 [OpenAPI 文件](docs/business.openapi.json)。源码和联调包内有本机样片服务与检查工具。
- 播放器可以单独使用，支持本地文件、按季整理的目录和已获授权的 HTTPS 片单。运行和编译客户端均无需 Go 或 Node.js。

## 先试播

在 Linux x86_64 测试包解压目录或工程的 `dist/` 目录运行。首选 Arch、Wayland、Vulkan 和支持 DMA-BUF 的驱动。需要系统的 libmpv、libcrypto-awslc、libgcc 和中文字体。本机测试使用 mpv 0.42.0。文件选择器需要可工作的桌面门户，打开官网需要 xdg-open。

```sh
./yingke-quiet --show 7481108346636864536 --episode 1
./yingke-quiet --show 7481108346636864536 --continue
./yingke-quiet --offline --null-audio samples/连播测试.m3u
./yingke-quiet samples/公版默片.m3u
./yingke-quiet --show 7481108346636864536
./yingke-quiet -- "/路径/剧名"
```

`yingke-quiet` 通过 systemd 用户服务和 Python 3 把应用和子进程绑定到一个逻辑核，目标为单核的 40% 以内，自动化测试也用此限制。Arch 包的应用菜单也使用这个入口。静音试播使用 `--null-audio`，关闭后重新启动即可使用正常音频输出。限速不能保证显卡功耗或风扇转速。请在有活动输出的桌面试播，首次加载可能要等几秒钟。

也可以直接运行 `./yingke`。此入口不施加启动脚本的 CPU 配额。独立单文件版内置同版本的播放进程，首次播放会写到 `$XDG_CACHE_HOME/yingke/bin`，不下载组件。若缓存分区带有 noexec，请使用压缩包中成对的 `yingke` 和 `yingke-mpv`，两者需位于同一目录。两种发行方式均依赖本机运行库。

## 从发现到播放

1. 在「发现」「分类」「排行榜」打开剧目，点「追剧」加入本机列表。「剧星榜」展示当前热门真人剧的演员，点头像可看作品。来源与覆盖范围见 [接口记录](docs/SOURCES.md)。
2. 按 Ctrl + K 输入片名、演员或题材，按回车或点「搜索」提交。输入、停顿、清空都保留当前页面，不触发查询。输入框为空时可以点选最近搜索。也能粘贴官网详情页、播放页或完整剧集 ID 后提交。全站搜索受限时，界面会标出实际匹配范围。
3. 点击「立即播放」或具体集号会先在应用内检查本集公开资源。若来源不允许播放，会停在提示页。只有主动点「红果官网」等外链按钮才会请求浏览器打开官网。若有可自行播放的文件，点击「关联片源」选择文件或 M3U，也可以关联系列目录。通过「解除关联」保留原文件和本地进度。
4. 直接拖入视频、目录或片单也能播放。本地目录按文件名里的数字排序。多季目录使用 `剧名/S01/E01.mp4`、`剧名/S02/E01.mp4` 这样的两层结构。剧名目录不放视频。重开剧名目录优先选最近观看的季。同季通过分集标识续看，已播完的集自动前进，季末不会自动跨季。
5. 按 I 查看实际解码器、导入路径、丢帧等信息。若嵌入失败，客户端会尝试独立窗口。也可用 `--window` 直接启动。通过 `--hwdec auto|vulkan|nvdec|vaapi|no` 指定本次偏好。实际是否硬解以播放信息为准。

## 接入业务服务

默认无需配置。已有授权服务时，用 `--api-only ROOT` 只用指定来源，或用 `--api ROOT` 保留官网与服务的组合路由。ROOT 是服务根地址，不带末尾的 `/api`，不要放账号、口令、查询串或临时凭据。这两个选项使用不同的本地资料目录，重启续看时请保持地址和模式一致。

也可以使用 `--app` / `--app-only` 选择红果 App 来源。首次使用会执行匿名设备注册，设备身份与 Cookie 保存在 `$XDG_DATA_HOME/yingke/app/device.json`（权限 0600），不写入目录缓存或观看记录；`--app` 保留官网回退，`--app-only` 只访问 App 来源。ByteVC2 兜底需要单独的补丁版 FFmpeg：

```sh
bash scripts/build-bytevc2.sh
# 生成 build/bytevc2/x64/yingke-bvc2-ffmpeg，放到 yingke 同目录或设置 YINGKE_BVC2_FFMPEG
```

该转码器由 `vendor/bytevc2` 补丁构建，使用 GPLv3 配置，随发行包分发时需同时提供对应源码与许可声明。

联调包解压后可直接运行以下两条命令。源码目录先运行 `./scripts/quiet scripts/release`。第一条执行无图形界面的本地检查，第二条在你的桌面打开静音样片。两条命令都会自动限载，无需连接红果。

```sh
./scripts/integration test
./scripts/integration demo
```

## 片单与弹幕

只打开自己信任、有权使用的媒体。UTF-8 的 `.m3u` 文件按顺序列出相对文件路径或不含账号密码的 HTTPS 媒体链接。使用 `#PLAYLIST:` 设片名，用 `#EXTINF:` 标注每集标题。示例见 `samples/连播测试.m3u`。它重复播放同一段 24 秒的测试动画，便于验证切集和进度。应用不把完整的片单地址写入观看记录。请自行妥善保管片单文件。

想看真实远程选集效果，可以打开 `samples/公版默片.m3u`。它列出一部法国连载默片的前 4 集，播放时从维基共享资源读取，没有音轨。[各集来源](docs/SOURCES.md)列出了原始条目。该片单只用于独立验证网络播放。原站可能限流，若加载失败请等一段时间再重试。离线试播可用 `samples/连播测试.m3u`。

同目录同名的 `片名.danmaku.json` 是可选的本地弹幕，时间以秒为单位。

```json
[{"at":1.5,"text":"第一站到了"}]
```

## 快捷键

| 操作 | 快捷键 |
| --- | --- |
| 搜索、打开文件、设置 | Ctrl + K、Ctrl + O、Ctrl + 逗号 |
| 暂停或继续 | 空格、K |
| 后退或前进 5 秒 | ←、→ |
| 上一集、下一集 | P、N |
| 调节音量、静音 | ↑ 或 ↓、M |
| 减速、加速 | [、] |
| 回到片头、弹幕、播放信息 | 0、D、I |
| 全屏、退出面板或返回 | F11 或 F、Esc |
| 快捷键帮助 | ? |

## 数据与故障定位

- 官网、`--app` 和 `--app-only` 共用 `~/.local/share/yingke/library.sqlite3`，目录和海报分别缓存在 `~/.cache/yingke/catalogue-v3/` 下的 `website`、`mixed` 和 `app` 目录。旧版混合缓存不再读取。支持 XDG_DATA_HOME 和 XDG_CACHE_HOME。清理当前来源的缓存不删除历史记录、追剧、最近搜索和主题。
- 切换来源后先按原分集 ID 续看。官网和 App 的分集 ID 不同时，仅在同一部剧中按唯一的实际集号恢复。当前来源缺集时需手动选集。
- `--offline` 关闭目录联网、官网跳转及 HTTPS 片单播放。`--local` 与 `--history` 可直达对应页面。`--paused` 使首集暂停起播。网络错误可在页面重试。
- 可设 `YINGKE_METRICS=1` 启用播放统计。未默认启用。报告时请只分享去掉私人路径、查询参数及用户数据的片段。
- 设计有 8 套主题，颜色由 `assets/themes.json` 的 45 个语义色驱动，跟随系统时切换同一组明暗配色。

## 从源码构建

使用 rustup 准备 `rust-toolchain.toml` 指定的 Rust 及 rustfmt、clippy。需要编译工具链、pkg-config、Git、系统 libmpv、Wayland、Vulkan 和字体库。首次构建需要访问锁定的 Git 源和 Rust 注册表。启动器与构建脚本使用 systemd 用户会话和 Python。打包使用 GNU tar、zstd、binutils 和 desktop-file-utils。

```sh
./scripts/quiet scripts/release
./scripts/integration test
./dist/yingke-quiet --offline --null-audio samples/暮色列车.mp4
./scripts/quiet scripts/package
```

源码打包步骤会在 `dist/` 下输出单文件、带配额的启动器、Linux 压缩包、联调包、源码包、校验文件和使用归档摘要的 PKGBUILD。在该目录执行 `makepkg` 可从本地 Linux 包生成 Arch 包。无需安装即可测试。Arch 包装好后也可直接运行 `yingke-quiet`，样片位于 `/usr/share/doc/yingke/samples/`。详见 [验证记录](docs/REPORT.md)、[复现步骤](docs/TESTING.md) 和 [依赖说明](licenses/README.md)。
