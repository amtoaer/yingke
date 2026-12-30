# 映刻 0.2.0 接入手册

**建议从一部剧、两集和一条弹幕开始。** 在只用业务服务的模式下，先让详情返回第 1、4 集的稳定 ID，再用样片确认两集能分别打开。随后替换成你有权使用的资源。排好顺序后，连播还需要第 2 集。这样能把数据、播放权限、视频解码三类问题分别定位。

| 你手上的条件 | 最短路径 | 需要改动 |
| --- | --- | --- |
| 仅有本项目 | 用联调包运行本地样片和自动检查 | 无 |
| 已有返回相同业务 JSON 的授权服务 | 直接传入 `--api-only`，逐项验证后再试混合模式 | 无 |
| 有文档化的 Rust SDK 或获授权的数据接口 | 用进程内 `DramaSource` 提供目录、弹幕和资源 | 新建业务模块，在 `crates/desktop/src/sources.rs` 选用它 |
| 已有视频文件、目录或 HTTPS 片单 | 在详情页选「关联片源」，也可直接打开 | 无 |
| 只有红果网页链接或原项目源码 | 先用官网公开入口。红果 App 和受保护正片仍需平台提供访问及播放能力 | 下文的权限清单 |

**边界**　本版已经实现红果 App 的匿名设备注册、Cookie 会话、搜索/元数据/播放/弹幕签名和对应接口解析，也实现了 CENC-AES-CTR 的 MP4 解密、容器重写与本地回环媒体代理；H.264/HEVC 由 libmpv 直接播放，ByteVC2 需要同目录的 `yingke-bvc2-ffmpeg` 补丁转码器。真实接口与正片仍取决于可达网络、有效设备/地区和平台允许的访问范围。映刻不依赖原项目，也不会自动发现它。下文的 HTTP 路由是映刻接受的业务契约，不能当作红果 App 地址使用。

## 1　先用联调包跑通

进入 `yingke-0.2.0-integration-linux-x86_64` 解压目录。若在源码目录操作，先执行 `./scripts/quiet scripts/release`。脚本使用 Bash、systemd 用户会话、Python 3 和 OpenSSL 3。客户端另需 [README](../README.md) 列出的运行库。三种模式都将整组进程限制在单核 40% 的目标内。只执行第一条即可做无桌面验收。

```sh
./scripts/integration test
./scripts/integration demo
./scripts/integration gui
```

| 模式 | 用途 | 可核对的结果 |
| --- | --- | --- |
| `test` | Rust 检查器调用本地 HTTPS 服务，没有窗口 | 输出含 `PASS 18 business contract checks` 和 `PASS 2 handbook responses` |
| `demo` | 在当前桌面打开《暮色列车 · 样片》，静音 | 点第 4 集，按 I 查看解码和时钟。按 D 切换弹幕。关闭后清理本次测试资料 |
| `gui` | Sway 无头桌面的完整回归，另需 wtype、grim 和可用的图形驱动 | 截图和指标写入脚本提示的目录。要求实测环境支持 Direct 导入 |

`tests/contract.py` 只监听 127.0.0.1 的随机端口。临时 CA 只由测试子进程信任，不写系统证书库。它只提供虚构数据和随包附带的 24 秒动画，音轨用于测量时钟。六个集号共用同一份画面。测试服务不转发外部请求。目录故意乱序，弹幕时间倒序，分集号和标题可用于检查串集。默认不提供样片封面。

| 集号 | 测试行为 | 预期 |
| --- | --- | --- |
| 1、2 | 正常授权 | 第 1 集结束后按设置进入第 2 集 |
| 3 | 返回受保护状态 | 显示播放许可提示，不请求媒体 |
| 4 | 首次返回过期地址，第二次给可用资源 | 不读旧地址，只刷新一次。拖动后可在同一轮测试中重启续看 |
| 5 | HTTP 403 | 显示需要授权，不重试 |
| 6 | HTTP 429 | 显示请求过于频繁，不重试 |

## 2　全 Rust 的替换点

桌面程序的装配入口只有 `crates/desktop/src/sources.rs`。桌面默认通过 `Service::website_first` 组合官网与 App，官网分集不全时使用 App 目录。指定 `--api` 时仍优先使用外部服务的分集。业务客户端 `Api` 和官网的 `Provider` 都实现了 `crates/hongguo/src/service.rs` 中的 `DramaSource`。你可以在 Rust 进程内使用自己的授权客户端，运行时不需要额外的本地服务。

从源码根目录可以先直接运行 [Rust 示例](REPORT.html#rust-example)（`crates/hongguo/examples/in_process.rs`）。它只依赖工作区现有 crate。示例在内存中提供第 1、4 集，验证不会跨过缺集自动连播，第 4 集能收到 1.5 秒处的一条弹幕，播放请求明确返回 `AUTH_REQUIRED`。不启动 GUI，也不访问网络。首次编译需预先取齐 Cargo 依赖。

```sh
./scripts/quiet cargo run --locked --offline -j 1 -p yingke-hongguo --example in_process
```

在联调包和普通发行包里可以打开离线报告，查看「接入手册」里的示例源码。编辑和构建请用完整源码包。

1. 在 `crates/hongguo/src/` 下新增模块，在 `lib.rs` 导出类型。让类型可克隆且满足 `Send + Sync`，持有可复用的授权客户端。使用现有 `Error` 分类向上返回，原始响应留在适配层。
2. 实现下表的方法。可运行的例子在 `examples/in_process.rs`，回退行为的单元测试在 `service.rs` 的 `routing` 模块，完整 HTTP 实现在同文件的 `impl DramaSource for Api`。暂不支持的能力返回 `Error::Unsupported`。有目录权限但没有播放许可时返回 `Error::Authorization` 或 `Error::Protected`。
3. 在 `sources.rs` 把 `Service<Api>` 的类型和 `root.map(Api::new)` 的构造器一同换成自己的类型与构造器。保留 `Service::with_source(app, isolated)`。若构造器需要更多配置，集中在这个文件，避免把私密值放进命令行、缓存键或错误提示。
4. 先用 `--api-only` 验证独立来源，再测试 `--api` 的混合路由。若希望命令行检查器也覆盖新的 Rust 类型，一并修改 `crates/hongguo/examples/check_api.rs` 中的构造器。发行包内的检查器仅测试内置 JSON 适配器。

| 方法 | 输入和输出 | 必须保持的约束 |
| --- | --- | --- |
| `page` | `&Query → Result<Page, Error>` | 业务页标记 `Feed::Catalogue`，剧 ID 和演员 ID 用稳定字符串。详情中的 `Episode.id` 使用真实分集 ID，`Media::Catalogue { number }` 保存集号 |
| `stream` | `剧 ID、&Episode、优先清晰度 → Result<Stream, Error>` | 用户选集时才请求。只交付获准直接播放、通过检查的 HTTPS 媒体，临时地址留在内存。缺少权限时结束本次请求 |
| `comments` | `剧 ID、分集 ID → Result<CommentPage, Error>` | 时间相对本集起点，单位为秒。区分空列表、部分和截断。弹幕失败不终止视频 |
| `artwork` | `图片地址 → Result<Vec<u8>, Error>` | 可选。只接受来源允许的图片，无法处理时返回 `Unsupported` |

### 代码导航

若你熟悉原项目，可先打开[原项目到 Rust 的业务对照](SOURCES.md)。离线报告可展开这个版本的接口、类型定义和接线示例。`Result<T>` 在接口内部是 `std::result::Result<T, Error>` 的别名。类型摘录用于查看字段，运行示例请使用完整源码。

| 要调整的行为 | 先读哪里 |
| --- | --- |
| 选择业务来源 | `crates/desktop/src/sources.rs` 的 `connect` |
| 官网和业务服务谁先请求、何时回退 | `crates/hongguo/src/service.rs` 的 `Service::page`、`permit_fallback` |
| 业务字段、集号绑定、清晰度、弹幕去重 | `crates/hongguo/src/service/decode.rs` 的 `list`、`detail`、`stars`、`person_page`、`comments`、`stream` |
| 官网公开播放条件与 MP4 检查 | `crates/hongguo/src/play.rs` 的 `public_offer`、`check_mp4`、`mp4_init` |
| 导航取消和缓存 | `crates/desktop/src/net.rs` 的 `fetch`、`clean`、`Network::start` |
| 从详情到播放器 | `crates/desktop/src/state.rs` 的 `remote_start`、`apply_update`，以及 `playback.rs` 的 `launch`、`start_pending`、`resolved`、`poll_player` |
| 续看与跨集顺序 | `crates/core/src/lib.rs` 的 `Show::progress_id`、`Progress::resume_target`、`Show::next_episode`，以及 `crates/store/src/lib.rs` |
| 到达 libmpv 后没有画面 | `crates/desktop/src/bridge.rs`、`crates/mpv/src/main.rs`，先按 I 看实际解码器和导入路径 |
| 可重复的测试响应 | `tests/contract.py` 的 `data`、`check_cli` 和 `tests/business*.sh` |

## 3　已有业务服务时的最小验证

在联调包目录内运行。把环境变量设为已获授权的真实服务和 ID。下面的 `.example` 域名只作格式示意，不能直接联网使用。命令按操作逐次执行，`series`、`comments`、`play` 都会重新获取详情。检查器不会打印账号、业务 ID、媒体地址、弹幕内容或响应正文。

```sh
ROOT='https://catalogue.example'
SERIES='9000000000000000001'
ACTOR='9000000000000000301'
./scripts/integration check "$ROOT" series "$SERIES"
./scripts/integration check "$ROOT" comments "$SERIES" 4
./scripts/integration check "$ROOT" play "$SERIES" 4 720
./scripts/integration check "$ROOT" search '暮色列车'
./scripts/integration check "$ROOT" catalog
./scripts/integration check "$ROOT" hot
./scripts/integration check "$ROOT" stars
./scripts/integration check "$ROOT" actor "$ACTOR"
```

`series` 输出 `total`、`listed` 和最前面的 32 个真实集号。总集数比可选集数大是有效状态。`play` 成功返回 `"checked":"mp4_init"`，只说明资源声明和文件头通过了检查，尚未验证解码、拖动或音轨。退出码 0 表示操作成功，1 表示请求或结果不满足条件，2 表示用法有误。测试库的媒体只有 720P，优先选择 1080P 时仍会得到 720P。

```sh
./yingke-quiet --api-only "$ROOT" --show "$SERIES" --episode 1 --null-audio
./yingke-quiet --api-only "$ROOT" --show "$SERIES" --episode 4 --null-audio
./yingke-quiet --api-only "$ROOT" --show "$SERIES" --continue --paused --null-audio
```

在源码树使用上面的播放器命令时，改成 `./dist/yingke-quiet`。如需指标，在启动命令前加 `YINGKE_METRICS=1`。建议只留集号、时钟、尺寸、解码器、状态码和计数。

### 最小的两条响应

下例用虚构 ID，目录故意省略第 2、3 集。所有接口均为 GET，业务响应为 JSON。完整的请求参数和成功样例在 [OpenAPI 3.1 文件](business.openapi.json) 各操作的 `parameters` 与 `responses.200.content.application/json.example` 中。

`GET /api/series/9000000000000000001`

```json
{
  "series_id": "9000000000000000001",
  "series_title": "暮色列车 · 样片",
  "total": 4,
  "episodes": [
    {"vid": "9000000000000000102", "vid_index": 1},
    {"vid": "9000000000000000105", "vid_index": 4}
  ]
}
```

`GET /api/play/9000000000000000105?quality=auto`

```json
{
  "series_id": "9000000000000000001",
  "vid": "9000000000000000105",
  "encrypted": false,
  "url": "https://catalogue.example/media/demo.mp4",
  "quality": "720p",
  "width": 1280,
  "height": 720,
  "duration": 24
}
```

`encrypted: false` 只表示服务声明资源未加密。服务应先确认调用方有权播放本集，播放器还会单独检查文件头。若资源受保护或无法确认播放权限，请原样报告受限状态。没有授权时可用 HTTP 403，或返回 `{"success":false,"code":"PROTECTED"}`。媒体检查失败会在启动 libmpv 之前停止。

### 接口清单

| 路径 | 请求参数 | 推荐的成功响应 |
| --- | --- | --- |
| `/api/search` | `keyword`、`page` | `results[]`、`page`、`hasMore`。空列表是有效结果 |
| `/api/catalog` | `category`、`genre`、`page` | 同搜索，另有 `genres[{slug,label}]`。空题材表示全部 |
| `/api/actors/ranking` | `gender=all/male/female`、`page`、`limit=20` | `actors[]`、`gender`、`page`、`has_more`，可带名次、变化和统计日期 |
| `/api/actors/{actor_id}` | 路径里的演员 ID | `actor`，可带 `related_celebrities[]` |
| `/api/actors/{actor_id}/works` | `offset` 从 0 起，每次 20，`count=20` | `actor_id`、`works[]`、`offset`、`has_more`、`total_count` |
| `/api/series/{series_id}` | 路径里的剧 ID | 剧目字段、`total`、`episodes[]`，可附 `celebrities[]`、`related[]` |
| `/api/play/{vid}` | `quality=auto/1080p/720p/540p/480p/360p` | 单集资源。支持 `variants[]`、`expires_at`，后者为 Unix 秒 |
| `/api/danmaku/{series_id}/{vid}` | 两个路径参数 | `series_id`、`episode_id`、`items[{time,text}]`，可附 `partial`、`truncated` |

### 行为约定

- 服务根地址可以带部署前缀，例如 `https://catalogue.example/v1` 会访问 `/v1/api/…`。仅使用 HTTPS，回环开发服务的业务 JSON 也可使用 HTTP。地址不带用户名、密码、查询串或片段。业务请求不跟随重定向，不读取浏览器会话，不附加账户凭据。现有内置适配器适用于已经过访问控制、允许当前调用者直接读取的接口。
- 业务连接超时为 5 秒，单次请求最长 12 秒，JSON 上限 4,000,000 字节。建议一页不超过 200 部剧或 100 名演员，列表页码 1 至 50，演员作品最多 100 页。资料和作品的演员 ID、页码或偏移量必须对应。
- ID 按十进制字符串传递，长度 6 至 30 位。列表中的 `series_id`、`series_title` 对应 `Show.id` 和 `Show.title`。分集请求使用当前目录中的 `vid`，`vid_index` 为从 1 起的真实集号。客户端按集号排序，拒绝重复、越界或串剧。只在下一条的集号恰好加 1 时自动连播。搜索框直接输入 ID 需至少 15 位，较短的测试 ID 可用 `--show`。
- 媒体须为获准直接使用的 HTTPS MP4，路径以 `.mp4` 结尾。内置来源接受业务服务同源或 `https://hongguoduanju.com` 同源的资源。HTTP 回环开发服务可指向同主机的 HTTPS 媒体。仅限当前授权源，不能用任意第三方图片域名。临时查询串可随媒体地址保留在内存，不进入观看记录。
- 播放信息需明确 `encrypted=false` 或 `protected=false`，该声明只描述媒体状态，许可由服务方核实。每个候选清晰度独立检查。自动模式采用第一个有效候选，手动模式优先精确命中，其次选不高于目标的最接近项。若全部较高，取最低可用项。服务不提供多档时，实际播放清晰度可能与选项不同。
- 文件头检查发起一次有界 Range GET，要求状态 200 或 206 和媒体类型 `video/mp4`，前 512 KiB 内要有完整、可识别、无保护标记的前置 MP4 初始化信息。为保证拖动，建议支持 206 和按位置重新取流。播放器随后会重新打开地址，单次读取后即失效的地址不适用。当前未支持从这个业务接口播放 HLS、DASH、分片 MP4 或需要额外请求头的资源。
- 弹幕时间为秒，范围 0 至 86400，文本最长 100 个字符。按毫秒和文本去重，按时间排序后保留前 4000 条。已有部分有效结果时允许标记 `partial`，超过容量或服务端裁切时标记 `truncated`。列表为空不表示网络故障。
- 播放地址、播放许可和在线弹幕不持久化。在线进度以剧 ID 和实际集号为键，保存播放位置、时长和完成状态。刷新详情后即使 `vid` 改变，同剧同集也能续看。内置红果共用一份 SQLite 资料，外部服务按根地址和模式分别保存。

## 4　故障定位

### 先找最后一个成功步骤

用 `YINGKE_METRICS=1` 启动测试版，按同一组 `session` 和 `ep` 观察。以下内容摘自本次[样片日志](evidence/0.2.0/fixture.txt)，省略了无关字段。换集、切清晰度或重启播放进程时，会话号可能变化。

| 日志中看到的内容 | 说明 | 如果停在这里 |
| --- | --- | --- |
| `source=Catalogue … episodes=6` | 业务来源已返回详情，识别了 6 集 | 核对页面可选集号和稳定分集 ID。仅浏览详情不会提前取流 |
| `display init wait_ms=169 import_formats=28` | 设备已给出可导入的图像格式 | 这些数值因环境而异。冷启动最多等 10 秒，显式独立窗口无需等待 |
| `stream source=catalogue session=1 ep=4 … refreshed=true quality=720` | 选中第 4 集，检查了媒体头，本次刷新过一次地址 | 若只看到 `stream unavailable`，先运行 `./scripts/integration check "$ROOT" play "$SERIES" 4` 确定业务错误 |
| `player open session=1 ep=4` | 已启动播放进程 | 检查地址能否重复读取、TLS 信任和 libmpv 支持。此时还不能确认已出画 |
| `comments session=1 count=18` | 同集定时弹幕已返回，和视频异步加载 | 在播放器按 D 确认开关，检查时间是否以本集开头为零点 |
| `player tick … audio=10.875 … path=Direct` | 已有音频时间戳，Rune 已完成内嵌导入 | 连续观察两次以上。在非暂停状态下确认 `pos`、`audio` 和 `frames` 都增长 |
| `player eof session=1 ep=1` | 当前集自然结束 | 检查下一集是否连续、是否开启自动连播，以及下一次取流是否成功 |

官网的成功来源会显示 `source=Website` 和 `stream source=hongguo-public`。看到 `source=Cached` 时，缓存摘要可能没有分集信息。核对真实来源时还要确认服务地址。本机样片服务也会输出 `source=Catalogue`。

### 按错误码核对

| 现象或检查器返回 | 先检查什么 | 当前客户端行为 |
| --- | --- | --- |
| `INVALID_ADDRESS_OR_ID` | 根地址、媒体来源、文件后缀、数字 ID | 拒绝无效地址，避免向错误的主机发送请求 |
| `INVALID_RESPONSE` | 剧 ID、分集 ID、真实集号、`page/offset`、时间单位 | 不会把另一集的响应当成本集 |
| `UNAVAILABLE` 或 HTTP 404 | 分集是否真实列出、是否明确下架 | 不按总集数推算入口 |
| `AUTH_REQUIRED` 或 HTTP 401、403 | 当前调用者是否具有目录或本集播放权限 | 停止请求，提醒需要授权 |
| `PROTECTED` | 是否有明确的可直接播放声明，文件头能否通过检查 | 停在提示页。不向 libmpv 传受限资源。某些不兼容的 MP4 也可能在此被保守拒绝 |
| `EXPIRED` 或 HTTP 410 | UNIX 秒、系统时钟、地址是否能重复访问 | 取流时对已过期或余量不足 3 秒的结果最多刷新一次。已播放后如加载失败且已知过期时间已到，可按进度重开一次 |
| `RATE_LIMITED` 或 HTTP 429 | 服务配额及运营方给出的等待时间 | 不自动轮询，不切换来源重试 |
| `NETWORK`、`TIMEOUT`、`HTTP` | 域名、TLS 信任链、超时和状态码 | 报告服务错误，部分只读页面可显示已标注的缓存 |
| `TOO_LARGE` | 页大小、图片体积、弹幕数量 | 超出边界即停止读取 |
| `play` 返回成功但画面没有出现 | 是否能二次读取、libmpv 与 GPU 驱动、是否有活动桌面输出 | 用 `--window` 测独立窗口，用 `--hwdec no` 分离硬解故障。软件解码可能受 CPU 配额影响 |
| 重启后找不到进度 | 剧 ID、实际集号、续看设置，外部服务另核对地址和模式 | 在线进度跟随剧 ID 和集号。缺集或集号重复时停在选集页。旧在线进度不迁移 |

### 最少还要向内容方确认的事项

1. 获取目录和搜索的授权方式、可用字段、稳定 ID、真分页语义、访问频率及错误定义。若只获准读取目录，可以先单独验证 `search`、`catalog`、`series`。
2. 获取本集播放权限的正式接口、资源有效期、能否重复读取和定位。若内容只允许使用指定播放 SDK，需要平台提供支持 Linux 的组件和使用许可。当前播放器没有对应运行时，单改字段无法解决。
3. 取得弹幕读取权限、时间单位和完整性标记。社交评论没有播放时间轴，不应转换为定时弹幕。
4. 请内容方提供可用于验收的具体剧及集号，至少确认第 1、2、4 集的权限，并说明允许的测试地域和账号范围。无需把凭据发到报告、聊天或日志中。

## 5　交接验收单

- [ ] 在同一服务根地址下，搜索结果、详情、演员作品中的剧 ID 保持一致。成功的空列表仍显示为空。
- [ ] 先浏览和翻页，确认尚未请求播放资源。打开第 4 集时只请求第 4 集。播放面板、弹幕和历史中的集号一致。
- [ ] 第 1、4 集分别出画，按 I 能看到有进展的时间与音频时钟。保存一次静音截图和匿名测量记录。
- [ ] 拖动到一处新位置后关闭并重启，在相同来源和模式下通过 `--continue --paused` 核对进度。
- [ ] 第 1 集到达 EOF 后进入第 2 集。关闭自动连播后重做，确认停在第 1 集末尾。缺集时不跨号。
- [ ] 验证过期只刷新一次，未授权、限流、受保护响应不触发媒体 GET。切集后较早返回的弹幕不会覆盖当前集。
- [ ] 用 `sha256sum --check SHA256SUMS` 核对本地交付目录。对真实红果的验收另记来源、剧名、集号、日期、实际画面和受限项目。样片和其他客户端的结果分开列出。

实际完成情况见[本次报告](REPORT.md)。复现命令见[测试步骤](TESTING.md)。
