# 可复现的验收步骤

从源码目录开始。每条命令退出后再执行下一条。

## 构建和基础检查

```sh
scripts/release
tests/run.sh check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo run --locked -p yingke-hongguo --example probe
cargo run --locked -p yingke-hongguo --example public
python3 tests/site_check.py
tests/run.sh worker
```

探针只读目录和正常访问的官网页面，不保存网页正文、账号信息或媒体链接。断网运行时请跳过线上探针。worker 测试通过 socketpair 驱动发行版播放进程，确认音频时钟、暂停、定位、调速、自然结束和手动切集后复用同一进程、忽略旧会话指令。HTTPS 测试只在 127.0.0.1 随机端口提供项目自带的样片，临时证书仅由测试子进程信任。脚本使用 Python 3 和 OpenSSL。

## 红果实测和样片回归

`public` 和 `web` 使用 `dist/yingke` 连接红果。需要模拟数据的图形测试通过 `tests/run.sh` 在 `target/fixture/release/` 单独构建启用 `test-fixture` 的客户端和配套播放进程。两种构建都从主程序所在目录启动 `yingke-mpv`。测试程序只连接 `tests/contract.py` 在 127.0.0.1 上启动的临时 HTTPS 服务。正式版没有测试入口。模拟目录、视频与弹幕仅用于回归，不能据此判断真实红果的可用范围。

```sh
export RESULTS="$PWD/target/accept-$(date +%s)"
mkdir -p "$RESULTS/logs"
set -o pipefail
bash tests/run.sh manual
bash tests/run.sh business | tee "$RESULTS/logs/business.log"
bash tests/run.sh preferences
bash tests/run.sh public
python3 -B tests/handoff.py "$RESULTS" "$RESULTS/sanitized"
```

- `manual` 在隔离桌面打开模拟服务的剧集目录，分段输入两个中文剧名，分别按回车和点击「搜索」。验证输入、停顿、清空与取消没有额外请求，点选历史词可复用已有结果。整轮只允许一次目录请求、两次搜索请求。只写入提交过的两个词。
- `business` 运行测试版桌面客户端、SQLite、libmpv 和受控 HTTPS 服务。先第 4 集过期重取、弹幕、定位和重启，再第 1 集连播、拒绝响应、关键词搜索、点击选集、剧星及分类翻页。断言浏览时未预取正片、第 2 集的取流请求在第 1 集播完前发出且仅发一次、受限集未读取媒体、数据库没有临时地址或在线弹幕。最后用一份79 集模拟目录，切换到「73–79」组并点击第 79 集，确认单次加载和集号映射。末集只测试选择，不提供视频。
- `preferences` 在另一份资料中调整优先清晰度，检查画面重新加载后仍保留暂停和进度。再关掉自动连播，检查第 1 集播完后没有请求第 2 集。
- `public` 需要公网。在首页输入《家里家外》的剧 ID，打开详情，点击播放，拖动并重启续看。另测不存在的第 80 集，再跳至首集片尾，记录第 2 集播放或受限的实际结果。
- `handoff.py` 需要 Python 3.11 及以上。检查日志和浏览器调用记录，收集指定场景、截图与匿名指标，分别记录正式版和测试版中主程序与播放进程的 SHA-256。只处理上述隔离测试的输出。不要把日常配置、缓存或完整请求日志打包。

## 隔离桌面

需要 Sway、wtype、grim 和支持 GLES2 的驱动。测试使用临时 Wayland 套接字，关闭客户端真实音频输出，单独设置 XDG 目录，不向日常桌面发按键。若 Sway 解压在单独目录，可设置 SWAY_ROOT 指向含 usr/bin 和 usr/lib 的目录。第二次跑同一组前使用新的 RESULTS 目录，避免上次保存的进度干扰。选跑下列测试或在构建后执行 `tests/review.sh` 顺序跑完整套件，脱敏记录输出到本次新目录的 evidence 子目录。

```sh
export RESULTS="$PWD/target/run-$(date +%s)"
tests/run.sh smoke
tests/run.sh https denied
tests/run.sh drag motion episodes
tests/run.sh crash
tests/run.sh web
tests/run.sh ime nested
tests/run.sh fixtures idle
SECONDS_TO_MEASURE=24 tests/run.sh nh nv vh vv
tests/run.sh switch scale
tests/run.sh nh nv
```

| 套件 | 检查内容 |
| --- | --- |
| smoke | 从 HTTPS 样片服务播放，检查按键、首集自然结束后自动进入第 2 集和播放进程复用，再次启动后核对 SQLite 进度和首个 Direct 画面时间 |
| https | 检查启动的播放进程是否来自主程序所在目录，验证跨集复用、重启续看和临时地址未写入数据库 |
| denied | 样片服务允许媒体头检查，实际播放时返回 HTTP 429。验证未自动重试、未启动独立窗口、没有写入观看进度 |
| drag | 在暂停状态下用虚拟指针拖动进度条，核对落库时间 |
| motion | 开启弹幕并在画面上连续移动鼠标。采样《暮色列车》中央亮度，检查弹幕离屏时画面是否闪暗 |
| episodes | 在同一播放进程中从第 1 集切到第 4 集，快进两次后暂停并退出。重启后核对集号和播放时间 |
| crash | 仅终止隔离测试的播放子进程，等待客户端切换到独立窗口 |
| web | 使用默认来源检查真剧详情、追剧、演员作品、分类、榜单、中文搜索、设置、缩窄窗口。验证操作过程中没有打开浏览器 |
| ime | 在单独的 D-Bus 会话和临时配置下启动 Fcitx5 及本机拼音插件，输入 nihao 并选词，检查实际提交的文本 |
| nested | 在隔离的 Sway 上运行 niri，检查 Direct 和正常关闭，不启动系统桌面服务 |
| fixtures | 使用 FFmpeg 和 NVIDIA 视频编码器从自制动画生成 1080p 横屏 H.264 和竖屏 HEVC，使用封装复制生成 620 秒样片。硬件编码器仅为生成压力测试输入所需 |
| idle | 在空白观看历史页静止 60 秒，记录主进程 CPU 时间增量 |
| nh、nv | NVDEC 横屏 H.264、竖屏 HEVC。默认各 600 秒 |
| vh、vv | Vulkan Video 对应两种格式，可能由驱动回落，核对 decoder 字段 |
| switch | 首次加载后执行 20 次切集、画幅和窗口大小变化、快进。逐次收集文件描述符、内存和显存 |
| scale | 仅调整隔离的虚拟输出，依次使用 100%、125%、150%、200% 缩放。检查逻辑尺寸、快进后的播放位置和提交帧数，按 1 倍逻辑尺寸截图 |
| niri | 可在当前 niri 会话单独运行下方命令。短时打开一个静音测试窗口，只关闭测试进程自己的窗口，不截屏、不改输出配置 |

```sh
tests/run.sh niri
```

## 生成与复查测试包

在 Arch 上使用已安装的 makepkg、bsdtar 和运行依赖。只在工作区生成文件，测试不执行安装。离线 HTML 根据现有 Markdown、原始主题与报告截图生成。重新生成需安装 Python 的 `markdown-it-py`。直接打开 HTML 无需额外运行时。

```sh
python3 -B scripts/handbook.py
scripts/package
tests/package.sh
./dist/yingke --version
(cd dist && sha256sum --check SHA256SUMS)
```

`tests/package.sh` 检查 Linux、源码和 Arch 三个归档，确认两个运行包都只包含 `yingke` 和 `yingke-mpv` 两个可执行文件，逐字节比对后核对桌面入口和命令行参数，确认发行程序不包含测试入口。它用临时 HTTPS 服务分别测试 Linux 与 Arch 包内的播放进程。`tests/audit.py` 检查资料库、密钥文件、缓存、私有路径和额外视频，核对源码、历史报告和截图，最后生成 `dist/VERIFIED.md` 并更新 `SHA256SUMS`。

可选的 ByteVC2 组件通过 `scripts/build-bytevc2.sh` 独立构建。若已有 `dist/bytevc2/`，`tests/package.sh` 还会校验组件和源码归档，检查解码器、编码器、构建脚本及补丁。可将解压后的 `yingke-bvc2-ffmpeg` 放在客户端旁，或将 `YINGKE_BVC2_FFMPEG` 指向 `build/bytevc2/x64/yingke-bvc2-ffmpeg` 的绝对路径。

## 离线文档检查

文档生成后可直接在浏览器打开 `docs/REPORT.html`。页面没有服务端，内嵌 10 张历史截图和 8 套主题。请保留 `screenshots` 和 `evidence/0.2.0` 两个目录，以便打开高清截图和原始记录。

维护文档时可选用以下断网测试。仅这项自动化需要 Node.js、Playwright Core 和兼容的 Chromium。若本机已能解析 `playwright-core` 且已按默认路径准备其浏览器，可省略对应环境变量。运行客户端无需这些工具。

```sh
PW=/path/to/playwright-core CHROME_BIN=/path/to/chrome-headless-shell \
  node tests/handbook.cjs
```

它以 1340、390、320 像素三种宽度检查导航、引用、颜色、截图放大与命令复制。复制操作写入测试页内的临时变量，不触碰桌面剪贴板。

## 读数

- `decoder` 为 libmpv 的实际硬解器，`pix` 为当前像素格式，`path` 来自 Rune 的 last_import_path。Direct 只证明当前帧的 GPU 导入路径。解码、色彩转换、排版和合成仍可能有开销。
- `first_frame_ms` 从请求播放进程打开本集开始，到首个 DMA-BUF 提交给 Rune，包含首次启动进程的时间，不含此前的在线取流。无法用它推断屏幕实际亮起的时刻。frames 是向 Rune 成功提交的源帧计数。surface 是同一 NativeSurface 提交和完成的绘制次数，重绘会重复使用一帧。
- `tests/summary.py` 以播放位置至少 3 秒后的首个有效 Direct 样本为起点，按 24 fps 计算稳定区间 mpv 报告的丢帧比例。时钟差为同一次事件的 time-pos 和 audio-pts 之差，静音测试不衡量扬声器实际延迟。
- 每 30 秒读取一次 /proc。进程 CPU 仅汇总界面和播放进程，在测试中另有 Sway、采样等开销。RSS 为各进程之和，可能重复计入共享页。nvidia-smi 的进程显存与全卡显存分别统计，功率是全卡瞬时功率。驱动无法提供的读数记作 −1。
- 带有 YINGKE_METRICS 的诊断输出每秒最多一次常规汇报，另有启动和退出事件。
