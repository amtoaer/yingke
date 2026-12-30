# 本地测试版来源

本包供本地使用，未发布到软件仓库。没有为本项目原创部分代为指定公开发行许可证。

- Rune 取自 [anomalyco/rune](https://github.com/anomalyco/rune/tree/4acf278793a62a985f4f877817874e1dc82eda8f)，保留 MIT、字体和上游第三方声明。界面图标源文件位于 `crates/desktop/src/icons.rs`。
- Wayland 代理基于 [Mutsumi](https://github.com/MutsumiUniverse/Mutsumi/tree/c5b270909d76e56168c9d20b19a3c1982627ac05/src/video/mpv/proxy) 的 MIT 代码，在本项目中修改了帧队列、回收、回调和 Rune 对接。相关路线参考 [Tsukimi](https://github.com/tsukinaha/tsukimi)。没有改写 Rune 上游源码。
- 播放进程通过 libmpv2-sys 动态调用系统 [libmpv](https://github.com/mpv-player/mpv)，运行库、解码器及其驱动由当地系统提供。具体许可证取决于系统构建。在本机可通过 `pacman -Qi mpv` 查看包信息。
- Rust 依赖的版本与来源锁定于 `Cargo.lock`。构建脚本根据 Cargo 元数据收集 Linux 目标的包索引和本地可获得的许可证文本，索引末列对应文本编号。标为 see source 的条目可到对应源包查看。
- 红果的剧名、内容简介、演员和海报属于原权利人。页面来自[官网](https://hongguoduanju.com/)，仅在运行时按需加载。验收截图为本地测试记录。没有附带短剧视频、播放凭据或移动端私有组件。
- 《暮色列车》是工作区原有 `rune-player/assets/dusk.mp4` 的程序绘制测试动画。配套弹幕和连播片单专为测试编写。
- 《吸血鬼》（Les Vampires）由 Louis Feuillade 执导。片单链接指向维基共享资源标示为公有领域的 4 个无音轨视频，见[各集说明](../docs/SOURCES.md)。包内不含这些网络视频。
