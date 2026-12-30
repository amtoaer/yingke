# 可复现的验收步骤

从源码目录开始。每条命令退出后再执行下一条。构建和自动化均在独立用户 scope 内执行，每次限一个 Cargo 作业，单逻辑核亲和性、nice 16、40% CPUQuota，并用该 scope 的 CPU 时间调节任务组，留出短时波动余量。不要把限速脚本互相嵌套。

## 构建和接口

```sh
./scripts/quiet scripts/release
./scripts/quiet tests/run.sh check
./scripts/quiet cargo clippy --locked --workspace --all-targets -j 1 -- -D warnings
./scripts/quiet cargo run --locked -p yingke-hongguo --example probe
./scripts/quiet cargo run --locked -p yingke-hongguo --example public
./scripts/quiet cargo run --locked -p yingke-hongguo --example in_process
./scripts/quiet python3 tests/site_check.py
./scripts/quiet tests/run.sh worker
```

探针只读目录和正常访问的官网页面，不保存网页正文、账号信息或媒体链接。断网运行时请跳过线上探针。worker 测试通过 socketpair 驱动发行版播放进程，确认音频时钟、暂停、定位、调速、重复会话和自然结束。HTTPS 测试只在 127.0.0.1 随机端口提供项目自带的样片，临时证书仅由测试子进程信任。脚本使用 Python 3 和 OpenSSL。

## 两种来源的单独验收

先确认发行版和检查器来自同一次构建。在源码树中运行以下命令。在联调包中只需 `./scripts/integration test` 和 `./scripts/integration gui`，想手动交互时可执行 `./scripts/integration demo`。联调包不含编译环境，也不会更改系统信任库。

```sh
export RESULTS="$PWD/target/accept-$(date +%s)"
mkdir -p "$RESULTS/logs"
set -o pipefail
./scripts/quiet python3 -B tests/schema.py
./scripts/quiet bash tests/run.sh api | tee "$RESULTS/logs/api.log"
./scripts/quiet bash tests/run.sh manual
./scripts/quiet bash tests/run.sh business | tee "$RESULTS/logs/business.log"
./scripts/quiet bash tests/run.sh preferences
./scripts/quiet bash tests/run.sh public
./scripts/quiet python3 -B tests/handoff.py "$RESULTS" "$RESULTS/sanitized"
```

- `schema` 需要 Python 的 `jsonschema` 4，校验 8 个 GET 请求的参数和虚构响应。修改测试数据后可以先加 `--refresh` 更新 OpenAPI 样例，再运行普通校验。
- `api` 无需图形桌面。Rust 检查器对本机服务做 18 项检查，包括重复过期、跨集响应和缺少许可声明。还会从接入手册逐字读取两条精简响应，只将示例媒体地址换成本机样片。检查通过只代表声明和媒体头可用。
- `manual` 在隔离桌面打开本机测试目录，分段输入两个中文剧名，分别按回车和点击「搜索」。验证输入、停顿、清空与取消没有额外请求，点选历史词可复用已有结果。整轮只允许一次目录请求、两次搜索请求。只写入提交过的两个词。
- `business` 运行真实桌面客户端、SQLite、libmpv 和受控 HTTPS 服务。先第 4 集过期重取、弹幕、定位和重启，再第 1 集连播、拒绝响应、关键词搜索、点击选集、剧星及分类翻页。断言浏览时未预取正片、受限集未读取媒体、数据库没有临时地址或在线弹幕。最后用一份倒序返回的 79 集模拟目录，切换到「73–79」组并点击第 79 集，确认单次加载和集号映射。末集只测试选择，不提供视频。
- `preferences` 在另一份资料中调整优先清晰度，检查画面重新加载后仍保留暂停和进度。再关掉自动连播，检查第 1 集播完后没有请求第 2 集。
- `public` 需要公网。测试用 `--api` 指向一个只返回 HTTP 501 的回环服务，单独验证官网回退。回环服务不提供剧目或音视频。用映刻在首页搜索框输入《家里家外》的剧 ID，打开详情，点击播放，拖动、退出、重启，检查第 4 集是否缺席，并等首集自然结束后检查第 2 集。测试预期对应当时官网的可用范围。网站变化时应重新核对，不能把联调包的结果填在此项。
- `handoff.py` 需要 Python 3.11 及以上。先检查日志和浏览器调用记录，再只收集列出的场景、截图和匿名指标，绑定本次 `dist/yingke` 的 SHA-256。仅用于上述隔离测试。不要把日常配置、缓存或完整请求日志打包。

## 隔离桌面

需要 Sway、wtype、grim 和支持 GLES2 的驱动。测试使用临时 Wayland 套接字，关闭客户端真实音频输出，单独设置 XDG 目录，不向日常桌面发按键。若 Sway 解压在单独目录，可设置 SWAY_ROOT 指向含 usr/bin 和 usr/lib 的目录。第二次跑同一组前使用新的 RESULTS 目录，避免上次保存的进度干扰。选跑下列测试或在构建后执行 `./scripts/quiet tests/review.sh` 顺序跑完整套件，脱敏记录输出到本次新目录的 evidence 子目录。

```sh
export RESULTS="$PWD/target/run-$(date +%s)"
./scripts/quiet tests/run.sh smoke
./scripts/quiet tests/run.sh https denied
./scripts/quiet tests/run.sh drag seasons
./scripts/quiet tests/run.sh crash
./scripts/quiet tests/run.sh web
./scripts/quiet tests/binding.sh
./scripts/quiet tests/run.sh ime nested
./scripts/quiet tests/run.sh fixtures idle
SECONDS_TO_MEASURE=24 ./scripts/quiet tests/run.sh nh nv vh vv
./scripts/quiet tests/run.sh switch scale
./scripts/quiet tests/run.sh nh nv
```

| 套件 | 检查内容 |
| --- | --- |
| smoke | 播放样片片单，到达第一集 EOF，自动打开第二集，跳转、暂停、关闭。再次启动后检查 SQLite 和首个 Direct 画面时间 |
| https | 用本机 HTTPS 服务和映刻界面跑同一套连播与续看，再次启动时更换链接查询参数，检查能否续看，检查查询参数是否写入数据库 |
| denied | 本机 HTTPS 服务返回 HTTP 429，检查只请求一次、未启动独立窗口、没有写入观看进度，并保存重试界面的截图 |
| drag | 在暂停状态下用虚拟指针拖动进度条，核对落库时间 |
| seasons | 用样片建立两季，每季 4 集。先打开 S02，切到第 4 集，两次快进后暂停并退出。重开整个剧名目录，核对季、集、时间 |
| crash | 仅终止隔离测试的播放子进程，等待客户端切换到独立窗口 |
| web | 使用默认策略检查真剧详情、追剧、演员作品、分类、榜单、中文搜索、设置、缩窄窗口。点击独立的「浏览器打开」按钮时，测试专用 xdg-open 只记录链接类型，不启动浏览器 |
| tests/binding.sh | 选跑，需先完成 web。若希望完整套件包含此项，执行 `RUN_BINDING=1 ./scripts/quiet tests/review.sh`。复制该测试的公开条目缓存并离线运行。用独立 D-Bus 里的测试文件选择器关联自制片单，关闭并重启两次，从原详情页进入自有媒体。需要 dbus-python 及 PyGObject |
| ime | 在单独的 D-Bus 会话和临时配置下启动 Fcitx5 及本机拼音插件，输入 nihao 并选词，检查实际提交的文本 |
| nested | 在隔离的 Sway 上运行 niri，检查 Direct 和正常关闭，不启动系统桌面服务 |
| fixtures | 使用 FFmpeg 和 NVIDIA 视频编码器从自制动画生成 1080p 横屏 H.264 和竖屏 HEVC，使用封装复制生成 620 秒样片。硬件编码器仅为生成压力测试输入所需 |
| idle | 在本地片库静止 60 秒，记录主进程 CPU 时间增量 |
| nh、nv | NVDEC 横屏 H.264、竖屏 HEVC。默认各 600 秒 |
| vh、vv | Vulkan Video 对应两种格式，可能由驱动回落，核对 decoder 字段 |
| switch | 首次加载后执行 20 次切集、画幅和窗口大小变化、快进。逐次收集文件描述符、内存和显存 |
| scale | 仅调整隔离的虚拟输出，依次使用 100%、125%、150%、200% 缩放。检查逻辑尺寸、快进后的播放位置和提交帧数，按 1 倍逻辑尺寸截图 |
| niri | 可在当前 niri 会话单独运行下方命令。短时打开一个静音测试窗口，只关闭测试进程自己的窗口，不截屏、不改输出配置 |

```sh
./scripts/quiet python3 tests/niri.py dist/yingke
```

## 公开远程片单

可选命令 `./scripts/quiet tests/run.sh serial` 使用单独的真实网络片源，默认回归不会访问它。需要 FFprobe 和正常的 HTTPS 连接。先检查原始说明页和 4 个文件头的轨道信息，再将临时清单与交付链接逐字节比较，最后试播、跳到片尾、选集和重启。若站点限流请等候，脚本不会循环重试。此项不验证红果授权。详见[片源记录](SOURCES.md)。

## 生成与复查测试包

在 Arch 上使用已安装的 makepkg、bsdtar 和运行依赖。只在工作区生成文件，测试不执行安装。离线 HTML 根据现有 Markdown、原始主题、Rust 示例、接口样例与报告截图生成。重新生成需安装 Python 的 `markdown-it-py`。直接打开 HTML 无需额外运行时。

```sh
./scripts/quiet python3 -B scripts/handbook.py
./scripts/quiet scripts/package
./scripts/quiet tests/package.sh
./dist/yingke-quiet --version
(cd dist && sha256sum --check SHA256SUMS)
```

`tests/package.sh` 检查 Linux、联调、源码和 Arch 四个归档。它解压比较文件，校验桌面入口，逐一启动版本检查，运行联调包的接口断言、第 4 集测试，并在临时桌面打开 demo 窗口，点击第 4 集确认内嵌画面和弹幕，在隔离桌面分别使用解包后的 Linux 和 Arch 程序播放各自附带的样片。`tests/audit.py` 对解压目录检查资料库、密钥文件、缓存、私有路径和额外视频，核对源码树及文档所指的单文件版摘要。最后从四次解包播放的实际时钟生成 `dist/VERIFIED.md`，并更新 `SHA256SUMS`。

## 离线文档检查

文档生成后可直接在浏览器打开 `docs/REPORT.html`。页面没有服务端，内嵌 10 张截图、8 套主题和 Rust 源码片段。其余原图和日志位于同目录的 `evidence/0.2.0`，单独复制 HTML 时需要保留该目录才能打开这些补充链接。勾选状态只在当前页面保存。

维护文档时可选用以下断网测试。仅这项自动化需要 Node.js、Playwright Core 和兼容的 Chromium。若本机已能解析 `playwright-core` 且已按默认路径准备其浏览器，可省略对应环境变量。运行客户端、Rust 示例和联调包均无需这些工具。

```sh
PW=/path/to/playwright-core CHROME_BIN=/path/to/chrome-headless-shell \
  ./scripts/quiet node tests/handbook.cjs
```

它以 1340、390、320 像素三种宽度检查导航、引用、颜色、截图放大、接口及故障筛选、勾选记录与 Rust 示例。复制操作写入测试页内的临时变量，不触碰桌面剪贴板。

## 读数

- `decoder` 为 libmpv 的实际硬解器，`pix` 为当前像素格式，`path` 来自 Rune 的 last_import_path。Direct 只证明当前帧的 GPU 导入路径。解码、色彩转换、排版和合成仍可能有开销。
- `first_frame_ms` 从创建播放进程前开始，到首个 DMA-BUF 提交给 Rune。无法用它推断屏幕实际亮起的时刻。frames 是向 Rune 成功提交的源帧计数。surface 是同一 NativeSurface 提交和完成的绘制次数，重绘会重复使用一帧。
- `tests/summary.py` 以播放位置至少 3 秒后的首个有效 Direct 样本为起点，按 24 fps 计算稳定区间 mpv 报告的丢帧比例。时钟差为同一次事件的 time-pos 和 audio-pts 之差，静音测试不衡量扬声器实际延迟。
- 每 30 秒读取一次 /proc。进程 CPU 仅汇总界面和播放进程，在测试中另有 Sway、采样、限速器等开销。RSS 为各进程之和，可能重复计入共享页。nvidia-smi 的进程显存与全卡显存分别统计，功率是全卡瞬时功率。驱动无法提供的读数记作 −1。
- `scripts/quiet` 结束时报告的是整个 scope 的 CPU 使用率，包含子进程。带有 YINGKE_METRICS 的诊断输出每秒最多一次常规汇报，另有启动和退出事件。
