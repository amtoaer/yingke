# 映刻 0.2.0 的来源与验证范围

以下结果来自 2026 年 12 月 30 日这台 Linux 机器的读取。地区、时间、服务策略和内容授权都会影响结果。原项目、独立 SDK 核对、映刻的官网测试和样片服务各自取证。下表记录当时对官网单独进行的核对，当前客户端行为见[请求优先级对照](#请求优先级对照)。

## 映刻实际读取的红果官网

| 功能 | 本机观察 | 映刻行为 |
| --- | --- | --- |
| [发现](https://hongguoduanju.com/) | 27 条，4 个轮播，封面和横图可读 | 只为进入视区的内容加载图片 |
| [分类](https://hongguoduanju.com/category/real-drama) | 首次 24 条、25 个选项 | 题材按响应生成，支持翻页 |
| 榜单 | 热播、新剧、高分、热搜、真人、漫剧、AI 七个榜单首屏各 20 条 | 网站各榜保持独立，支持分页 |
| 关键词搜索 | 本次全站请求返回 HTTP 444 | 标明当前可搜索的公开列表、已浏览和本地范围。精确剧 ID、官网详情和播放链接可直达详情 |
| [演员作品](https://hongguoduanju.com/character/7410703442743678232) | 王道铁作品页 47 条 | 当时从热播剧主演中整理。现版剧星榜按服务返回的排名展示 |
| [家里家外](https://hongguoduanju.com/detail?series_id=7481108346636864536) | 共 79 集，20 名演职人员，页面列 3 个入口 | 只展示已有分集，另核对同组剧目 |
| [十八岁太奶奶驾到，重整家族荣耀第二部](https://hongguoduanju.com/detail?series_id=7530119479875882009) | 共 100 集，21 名演职人员，页面列 3 个入口 | 验证目录和分组，未由此推断播放权限 |
| [家里家外首集](https://hongguoduanju.com/player/7481108346636864536) | 网页有匹配本集的公开 VideoObject，360 × 640，约 213.67 秒 | 读取公开入口并核对剧、集、免费与可访问状态，检查媒体后由 libmpv 播放 |
| 同剧第 2、3、4 集 | 第 2、3 集未提供符合条件的直接资源，第 4 集无官网分集入口 | 不推算地址，不主动跳转浏览器。首集结束后切到第 2 集会提示限制 |
| 在线弹幕 | 未取得官网提供的分集弹幕数据 | 在另行配置的业务来源中按需读取。用户文件仍支持同名本地弹幕 |

本机[关键词搜索画面](evidence/0.2.0/search-results.png)中，结果上方明确显示 HTTP 444 和本次实际查找范围。「家里家外」及续作来自局部匹配。按公开剧 ID 进入详情的验证独立进行。

本次复查中，向官网 `GET /api/search/result` 单独提交完整关键词，返回 HTTP 444 和 `Access Denied`，响应头含 `X-TT-System-Error: 3`。同一环境首页和搜索页面返回 200，但搜索页的 HTML 没有结果链接。[IANA 状态码表](https://www.iana.org/assignments/http-status-codes/http-status-codes.xhtml)没有给 444 规定通用含义。本次可以确认请求被拒，具体规则未知。手动提交能避免发送未输入完整的关键词，无法保证网站接受请求。

上版保留了网页播放器的保护标志。单看该标志会漏掉网页另行明确提供的公开首集。0.2.0 对照了页面声明、同一分集的公开对象、媒体头和实际播放器时钟。单看分集总数、试看入口数量或元数据里的可播放标志，也无法证明后续集数可以在第三方播放器内播放。

## 原项目、独立核对与映刻的区别

- [hongguo-open-player](https://github.com/zfdang/hongguo-open-player/tree/f2257d165b192fee6a177098666f346d6f8f396e) 的[端到端测试](https://github.com/zfdang/hongguo-open-player/blob/f2257d165b192fee6a177098666f346d6f8f396e/test/verify-e2e.js#L95-L160) 涵盖后续集号的程序内播放。测试说明该项目的设计范围，无法据此证明所有剧的所有集数在本机一直可播。映刻没有打包它的 Electron、Node 或 Go 服务。
- 独立核对使用了上游 SDK 的普通公开业务调用。一次搜索返回 19 条，分类返回 18 条，《家里家外》目录共 79 集，首集开头约 64 秒有 36 条分集弹幕。第 1、5 集取流均报告受保护。这里只记录去标识后的结论。没有把核对工具、临时状态或原始响应放进映刻。这些数值不计入映刻的真实移动端验收。
- 移动分享页的试读核对中，选择第 4 集后页面实际仍返回首集 30 秒片段。页面评论也缺乏分集时间轴。两者均未接作正片或弹幕。
- 映刻当前内置官网和 App 目录查询，也支持单独配置只读业务服务。下方的策略对照依据源码。上面的官网实测和独立 SDK 核对都不能证明映刻已从 App 获得完整分集或播放权限。

### 如果只使用 App 来源

以下核对的是原项目 `f2257d1` 的实现范围。没有逐一验证生产接口可用性，未把这些能力计入映刻实测。

| 功能 | 原项目的处理方式 | 只用 App 时的差异 |
| --- | --- | --- |
| 搜索 | [本地服务](https://github.com/zfdang/hongguo-open-player/blob/f2257d165b192fee6a177098666f346d6f8f396e/src/server/services/dramaService.js#L19-L59)先用官网，失败后尝试 App，成功的空列表保持为空 | App 有独立搜索和翻页，结果可能不同 |
| 分类与发现 | [App 目录](https://github.com/zfdang/hongguo-open-player/blob/f2257d165b192fee6a177098666f346d6f8f396e/src/server/native/hongguo-app-catalog.js#L7-L9)有真人剧、漫剧、AI 剧分类，支持总热榜及三类热榜 | 可用总热榜做发现首页。未找到与官网轮播、新剧、高分、热搜等价的实现 |
| 剧星与演员 | [演员服务](https://github.com/zfdang/hongguo-open-player/blob/f2257d165b192fee6a177098666f346d6f8f396e/src/server/services/dramaService.js#L171-L191)支持剧星榜、演员资料和作品翻页 | 有独立的演员查询，不能据此推断每部剧都有完整演职员表 |
| 剧集与选集 | [分集来源顺序测试](https://github.com/zfdang/hongguo-open-player/blob/f2257d165b192fee6a177098666f346d6f8f396e/test/unit/episode-fallback.test.js#L7-L24)验证通常先官网、再 openhongguo、最后 App 详情 | App 详情会校验列表完整性，输出剧名、封面、简介、集数和分集。该分支没有输出官网详情中的标签、评分、演职员数组 |
| 弹幕与播放 | [原项目特性](https://github.com/zfdang/hongguo-open-player/blob/f2257d165b192fee6a177098666f346d6f8f396e/README.md#L49-L59)包含按集获取的定时弹幕和应用内播放 | 能列出分集、取得播放信息和真正播放是三项独立的验收。仅接入目录与会话不足以播放受保护内容 |

## 从原项目的界面行为定位到 Rust

下表对照上游 `f2257d1` 的客户端业务调用。左列链接固定在核对时的提交。映刻能独立运行，表中的地址是两边各自的应用层约定，不代表平台允许直接访问的移动端地址。接入时先看右列的差异，避免假定两个程序可以无条件互换服务端。

| 上游界面使用方式 | 映刻中的入口 | 接入时要核对 |
| --- | --- | --- |
| [搜索、分类和翻页](https://github.com/zfdang/hongguo-open-player/blob/f2257d165b192fee6a177098666f346d6f8f396e/src/client/js/app.js#L783-L815) | `Query::Search`、`Query::Category` → `Api::page` → `decode::list` | 关键词为 `keyword`，`page` 从 1 起。题材过滤用 `genre`，成功的空列表不触发回退 |
| [剧星榜](https://github.com/zfdang/hongguo-open-player/blob/f2257d165b192fee6a177098666f346d6f8f396e/src/client/js/app.js#L901-L925) | `Query::Stars` → `decode::stars` | 按 `gender`、`page`、`limit` 区分榜单和分页，保留来源给出的顺序 |
| [演员资料](https://github.com/zfdang/hongguo-open-player/blob/f2257d165b192fee6a177098666f346d6f8f396e/src/client/js/app.js#L980-L1006)与[作品翻页](https://github.com/zfdang/hongguo-open-player/blob/f2257d165b192fee6a177098666f346d6f8f396e/src/client/js/app.js#L1036-L1056) | `Query::Actor` → `Api::person` → `decode::person_page` | 每次取 20 条，下页偏移从 20 起。资料和作品需要绑定到同一演员 ID |
| [剧目详情与分集](https://github.com/zfdang/hongguo-open-player/blob/f2257d165b192fee6a177098666f346d6f8f396e/src/client/js/app.js#L1769-L1787) | `Query::Detail` → `decode::detail` | 目录只保存稳定 ID 和集号。重复集号、错误归属会被拒绝，缺集不跨号自动播放 |
| [按剧和集读取弹幕](https://github.com/zfdang/hongguo-open-player/blob/f2257d165b192fee6a177098666f346d6f8f396e/src/client/js/app.js#L411-L433) | `DramaSource::comments` → `decode::comments` | 每一条需要相对本集起点的秒数，切集后忽略旧响应 |
| 选集或自动连播取流 | `DramaSource::stream` → `State::resolved` → `Worker` | 需要来源授权且符合播放器条件的可用资源。播放接口的字段、允许的媒体类型和保护状态见[接入手册](INTEGRATION.md) |
| 追剧、历史和偏好 | `yingke-store`、SQLite | 内置红果按剧 ID 和实际集号续看，外部服务单独存储 |

## 请求优先级对照

对照原项目 [f2257d1 的业务服务](https://github.com/zfdang/hongguo-open-player/blob/f2257d165b192fee6a177098666f346d6f8f396e/src/server/services/dramaService.js#L19-L102)和[分集查询](https://github.com/zfdang/hongguo-open-player/blob/f2257d165b192fee6a177098666f346d6f8f396e/src/server/native/hongguo.js#L267-L309)。映刻直接启动即可使用内置红果服务，无需为同一部剧切换来源。

| 场景 | 原项目 | 映刻默认行为 |
| --- | --- | --- |
| 打开首页 | App 热播总榜 | 保留官网发现页、轮播和推荐 |
| 手动搜索 | 官网优先，失败后尝试 App。成功的空结果保留为空 | 优先级相同，只有允许回退的错误才尝试 App。搜索不可用时可标明范围做局部匹配 |
| 热播总榜 | App 总榜失败后按常规搜索顺序搜「热播」 | 保留 App 总榜，再在 App 内搜「热播」的策略 |
| 真人、漫剧、AI 剧分类及热榜 | App | App。映刻另保留官网新剧、高分和热搜榜 |
| 剧星榜、演员和作品 | App | App |
| 详情和分集 | 通常先查官网有效分集编号，再试 openhongguo 和 App 详情 | 先看官网实际列出的集号是否从 1 连续到总集数。缺集时自动查询同一剧 ID 的 App 目录。没有 openhongguo 中间层 |
| 选集和播放 | 以分集编号按需取流 | 详情页只展示一份分集表。选集时获取本集资源。自动连播只提前请求相邻的下一集。访问被拒或限流时停止请求 |

映刻按同一剧 ID 补齐演员、简介和推荐。两份目录都不完整时，采用条目更多的那一份，同样多时采用 App 目录。不会按标题拼接两部剧，也不会用总集数生成未知分集。普通网络错误时仍可显示已收到的入口。仅有部分分集时，详情页显示已加载数量和「重新加载」，下次打开会自动重新查询。在线和本地剧目的详情页与播放器侧栏都按已加载的分集数量显示选集。24 集以内全部平铺，超过 24 集时每 24 集一组，切换分组无需重新请求目录。

在线进度按剧 ID 和真实集号记录，播放和弹幕仍取当前分集的标识。开发版不迁移旧在线进度。本地文件按文件标识续看。额外指定 `--api ROOT` 时优先使用外部服务分集并补充官网资料，`--api-only ROOT` 只访问该服务。不同外部服务按地址和模式分别保存资料，详见[接入手册](INTEGRATION.md)。

## 额外的公开网络片源

为了独立验证从远程服务器播放真实剧集的路径，`samples/公版默片.m3u` 列出了 Louis Feuillade 导演的法国连载默片《吸血鬼》（Les Vampires）前四集的原始 WebM 链接。维基共享资源在各集的说明页标示为公有领域。此片单不来自红果。

| 集数 | 原始条目 | 本机读取的媒体头 |
| --- | --- | --- |
| 1 | [La tête coupée](https://commons.wikimedia.org/wiki/File%3ALes_Vampires_-_La_t%C3%AAte_coup%C3%A9e_%281915%29.webm) | HTTP 206，VP8，无音频轨 |
| 2 | [La Bague qui tue](https://commons.wikimedia.org/wiki/File%3ALes_Vampires_-_La_Bague_qui_tue_%281915%29.webm) | HTTP 206，VP8，无音频轨 |
| 3 | [Le Cryptogramme rouge](https://commons.wikimedia.org/wiki/File%3ALes_Vampires_-_Le_Cryptogramme_rouge_%281915%29.webm) | HTTP 206，VP8，无音频轨 |
| 4 | [Le Spectre](https://commons.wikimedia.org/wiki/File%3ALes_Vampires_-_Le_Spectre_%281916%29.webm) | HTTP 206，VP8，无音频轨 |

仅保存不含认证参数的公开链接和验收截图。视频由原站提供。首次检查第 3 集时遇到 HTTP 429，等待后改为逐集间隔请求，4 个文件头都能读取。第 1 集跳到片尾后自动打开了第 2 集。第 4 集首次加载遇到限流，按服务器要求等待后成功播放，重启时恢复到原位置，见 [0.1.0 的网络播放测试](REPORT-0.1.md)。打开这个可选片单需要访问维基共享资源，实际速度和可用性因网络而异。
