# 测试指南

在仓库根目录运行 `cargo xtask --help` 查看所有任务。自动化测试仅使用项目样片和模拟数据，无需红果账号，也不会请求红果官网或 App。

## 日常检查

```sh
cargo fmt --all -- --check
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets --all-features
```

单元测试随各自模块维护。需要回归播放行为时，再运行以下命令。

```sh
cargo xtask test
```

测试命令将配套的 `yingke-mpv` 和启用 `test-fixture` 的客户端构建到 `target/fixture/release/`，串行运行 [Rust 集成测试](../crates/desktop/tests/playback/main.rs)。测试依赖 OpenSSL、libmpv、Sway、wtype、grim，以及支持 GLES2、Vulkan 和 DMA-BUF 导入的驱动。单独解压的 Sway 可通过 `SWAY_ROOT` 指定包含 `usr/bin` 和 `usr/lib` 的目录。

每个测试在临时目录中启动独立的 HTTPS 服务，只监听 `127.0.0.1` 的随机端口。证书仅传给测试子进程。桌面场景使用隔离的无头 Sway、临时配置与数据库，音频输出设为 `null`。测试结束后清理子进程与临时目录。

| 命令 | 验证内容 |
| --- | --- |
| `cargo xtask test worker` | 无需桌面。通过项目的 IPC 协议验证加载、音频时钟、暂停、定位、倍速、手动卸载、自然结束、旧会话指令与进程退出 |
| `cargo xtask test core` | 默认套件，包含 worker。用《暮色列车》验证预取与跨集复用、续看、暂停切画质、过期重取、关闭连播、小窗边缘拖拽和换集时保留窗口尺寸、进度与播放控制、弹幕恢复、播放快捷键、弹幕与鼠标移动、受限片源和播放进程异常退出 |
| `cargo xtask test ui` | 验证搜索长列表滚动续载与去重、分类短列表自动补齐、选集与剧星。检查浏览时不预取媒体，79 集剧目能切到最后一组并选中第 79 集 |
| `cargo xtask test platform` | 在隔离的 D-Bus 上验证 MPRIS 分集信息、定位、切集和播放控制，以及托盘隐藏与恢复、重复启动唤起原窗口。另测 Fcitx5 拼音输入，以及嵌套 niri 下将小窗移到新工作区后的画面连续性、四角拖拽与退出。需安装 swaybar、Fcitx5 和拼音插件、niri |

可以组合运行，例如 `cargo xtask test core ui`。日常的 Cargo 测试不会启动桌面套件。导航、选集和续看参数仅在启用 `test-fixture` 的客户端中可用，可运行 `target/fixture/release/yingke --help` 查看。

## 按需测量

```sh
cargo xtask test idle
cargo xtask fixtures
CODEC=hevc HWDEC=nvdec SECONDS_TO_MEASURE=60 cargo xtask test soak
cargo xtask test switch
```

- `idle` 在空白历史页测量主进程资源占用。
- `cargo xtask fixtures` 用 FFmpeg 和 NVENC 从自制样片生成横屏 H.264 与竖屏 HEVC 视频，循环封装为 620 秒，写入 `target/test-media/`。只有 `soak` 和 `switch` 使用这些视频。
- `soak` 每次测量一种组合。默认 `CODEC=h264`、`HWDEC=auto`，可改为 `hevc` 和客户端支持的解码选项。以日志的 `decoder` 为准。`idle` 和 `soak` 默认测量 60 秒，支持 5 至 600 秒。
- `switch` 连续切集 20 次，交替播放横竖屏视频，循环使用 100%、125%、150% 和 200% 缩放。逐次检查快进后的位置、提交帧数、进程复用与文件描述符数量。

测量结果输出到终端。CPU 和 RSS 汇总测试客户端及其播放进程，RSS 可能重复计入共享内存。可用时，`nvidia-smi` 还会报告整卡功率和显存占用。稳定段从第 3 秒开始统计。`Direct` 表示 Rune 通过 DMA-BUF 导入画面，`p95_clock_diff_ms` 是视频与音频时钟绝对差的第 95 百分位，无法衡量扬声器延迟。

## 发行包检查

```sh
cargo xtask release
cargo xtask package
cargo xtask check-package
```

检查 SHA-256、源码内容、可执行文件清单、桌面入口和许可证，确保发行程序不含测试入口。Linux 包中的两个程序必须和构建产物逐字节一致，解包后的播放进程还要通过 Rust IPC 测试。安装了 makepkg 时，额外构建并检查未签名的 Arch 包。整个流程不执行系统安装。

可选组件由 `cargo xtask bytevc2` 单独生成。若存在 `dist/bytevc2/`，还会核对组件校验和、BVC2 解码器、libx264 编码器及对应源码与补丁。
