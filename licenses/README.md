# 本地测试版来源

本包供本地使用，未发布到软件仓库。项目整体按 **GPL-3.0-only** 分发；见仓库根目录 [`LICENSE`](../LICENSE)。

- 红果 App 设备注册、请求签名、CENC 解密/重写与媒体代理参考了 [hongguo-open-player](https://github.com/zfdang/hongguo-open-player)（提交 `f2257d165b192fee6a177098666f346d6f8f396e`）及其标注的 GPL-3.0-only 上游实现。注：该参考仓库的 `package.json` 和源文件 SPDX 标注为 GPL-3.0-only，但仓库根部 `LICENSE` 文件实际是 AGPL-3.0 文本，存在不一致；本项目按源文件与 `package.json` 的 GPL-3.0-only 标注处理。
- V5 播放取址与真实设备 medusa 报文参考了 [openhongguo](https://github.com/beilunyang/openhongguo/tree/7df167c9572e7c12ed00f009bb212190eb7175f6)（Apache-2.0）；该 SDK 是原项目主分支 PR #122 采用的匿名设备兜底通道。
- 可选的 ByteVC2 转码组件使用 x264 和带补丁的 FFmpeg。组件包和对应源码包由 `cargo xtask bytevc2` 独立生成。分发时请一并提供对应源码、补丁和本目录许可声明。

- Rune 取自 [anomalyco/rune](https://github.com/anomalyco/rune/tree/4acf278793a62a985f4f877817874e1dc82eda8f)，保留 MIT、字体和上游第三方声明。界面图标源文件位于 `crates/desktop/src/icons.rs`。
- 19 套界面配色取自 [Lyrune v1.12.1](https://github.com/amtoaer/lyrune/blob/ee286b32d4d2058180688a1e876ca9fae552fc4a/crates/lyrune/src/design.rs)，针对映刻的文字对比度和视频控件做了调整。
- Wayland 代理基于 [Mutsumi](https://github.com/MutsumiUniverse/Mutsumi/tree/c5b270909d76e56168c9d20b19a3c1982627ac05/src/video/mpv/proxy) 的 MIT 代码，在本项目中修改了帧队列、回收、回调和 Rune 对接。相关路线参考 [Tsukimi](https://github.com/tsukinaha/tsukimi)。没有改写 Rune 上游源码。
- 播放进程通过 libmpv2-sys 动态调用系统 [libmpv](https://github.com/mpv-player/mpv)，运行库、解码器及其驱动由当地系统提供。具体许可证取决于系统构建。在本机可通过 `pacman -Qi mpv` 查看包信息。
- Rust 依赖的版本与来源锁定于 `Cargo.lock`。构建脚本根据 Cargo 元数据收集 Linux 目标的包索引和本地可获得的许可证文本，索引末列对应文本编号。标为 see source 的条目可到对应源包查看。
- 红果的剧名、内容简介、演员和海报属于原权利人。页面内容由[红果官网](https://hongguoduanju.com/)和 App 按需提供。验收截图为本地测试记录。没有附带短剧视频、播放凭据或移动端私有组件。
- 客户端内置红果 8662 表情包的 53 张 PNG 原图，编号对应[官网播放器的表情表](https://lf-fe.fqnovelstatic.com/obj/novel-fanqie-fe/growth/incentive-h5-monorepo/apps/hongguo/static/js/player.913b759022.js)，例如[第 20 号「笑哭」](https://lf3-static.bytednsdoc.com/obj/eden-cn/ukj-slcvu-oadvyn/ljhwZthlaukjlkulzlp/share/emoji/8662/emoji_dr_20.png)。图片权利归原权利人，尚未确认再分发授权。
- 《暮色列车》是工作区原有 `rune-player/assets/dusk.mp4` 的程序绘制测试动画。源码包中的自动化测试通过临时 HTTPS 服务播放该样片。
- 旧版测试使用了 Louis Feuillade 执导的《吸血鬼》（Les Vampires）。维基共享资源将相关视频标示为公有领域，见[各集说明](../docs/SOURCES.md)。包内不含这些网络视频。
