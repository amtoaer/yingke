use std::ops::Range;

macro_rules! png {
    ($id:literal) => {
        include_bytes!(concat!(
            "../../../assets/hongguo/emoji_dr_",
            stringify!($id),
            ".png"
        ))
    };
}

const STICKERS: [(&str, &[u8]); 53] = [
    ("[微笑]", png!(1)),
    ("[偷笑]", png!(2)),
    ("[笑]", png!(3)),
    ("[什么]", png!(4)),
    ("[害羞]", png!(5)),
    ("[爱慕]", png!(6)),
    ("[飞吻]", png!(7)),
    ("[奸笑]", png!(8)),
    ("[尬笑]", png!(9)),
    ("[思考]", png!(10)),
    ("[撇嘴]", png!(11)),
    ("[做鬼脸]", png!(12)),
    ("[酷]", png!(13)),
    ("[翻白眼]", png!(14)),
    ("[惊呆]", png!(15)),
    ("[震惊]", png!(16)),
    ("[送心]", png!(17)),
    ("[委屈]", png!(18)),
    ("[快哭了]", png!(19)),
    ("[笑哭]", png!(20)),
    ("[哭]", png!(21)),
    ("[大笑]", png!(22)),
    ("[舔屏]", png!(23)),
    ("[怒]", png!(24)),
    ("[捂脸]", png!(25)),
    ("[吐]", png!(26)),
    ("[恐惧]", png!(27)),
    ("[抓狂]", png!(28)),
    ("[敬礼]", png!(29)),
    ("[石化]", png!(30)),
    ("[OK]", png!(31)),
    ("[赞]", png!(32)),
    ("[爱心]", png!(33)),
    ("[伤心]", png!(34)),
    ("[KISS]", png!(35)),
    ("[懂了]", png!(36)),
    ("[探究]", png!(37)),
    ("[重拳出击]", png!(38)),
    ("[吃瓜]", png!(39)),
    ("[盯]", png!(40)),
    ("[你细品]", png!(41)),
    ("[赶稿中]", png!(42)),
    ("[注意]", png!(43)),
    ("[饱了]", png!(44)),
    ("[码住]", png!(45)),
    ("[学会了]", png!(46)),
    ("[顶帖]", png!(47)),
    ("[求爆更]", png!(48)),
    ("[求关注]", png!(49)),
    ("[爽]", png!(50)),
    ("[鼓掌]", png!(51)),
    ("[没看够]", png!(52)),
    ("[送花]", png!(53)),
];

pub fn comment_stickers(text: &str) -> impl Iterator<Item = (Range<usize>, &'static [u8])> + '_ {
    text.match_indices('[').filter_map(move |(start, _)| {
        let end = start + text[start..].find(']')? + 1;
        let (_, png) = STICKERS.iter().find(|(tag, _)| *tag == &text[start..end])?;
        Some((start..end, *png))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hongguo_tags_preserve_surrounding_text_and_unknown_brackets() {
        let text = "好名字[笑哭][捂脸]😂[未知][OK][送花][";
        let mut found = comment_stickers(text);
        for (name, png) in [
            ("[笑哭]", png!(20).as_slice()),
            ("[捂脸]", png!(25)),
            ("[OK]", png!(31)),
            ("[送花]", png!(53)),
        ] {
            let (range, image) = found.next().unwrap();
            assert_eq!(&text[range], name);
            assert_eq!(image, png);
        }
        assert!(found.next().is_none());
    }
}
