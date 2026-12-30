//! Original glyphs on a 24-point grid, rasterized by Rune at the current display scale.
use rune::Icon;

macro_rules! stroke {
    ($name:ident, $d:literal) => {
        pub static $name: Icon = Icon {
            name: stringify!($name),
            view: 24.,
            body: concat!(r#"<path stroke="currentColor" fill="none" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.85" d=""#, $d, r#""/>"#),
        };
    }
}
macro_rules! solid {
    ($name:ident, $d:literal) => {
        pub static $name: Icon = Icon {
            name: stringify!($name),
            view: 24.,
            body: concat!(r#"<path fill="currentColor" d=""#, $d, r#""/>"#),
        };
    };
}
solid!(
    PLAY,
    "M6 4.6Q6 2.5 8 3.5L20 10.5Q22 12 20 13.5L8 20.5Q6 21.5 6 19.4Z"
);
solid!(
    PAUSE,
    "M5 4Q5 3 6 3H9Q10 3 10 4V20Q10 21 9 21H6Q5 21 5 20ZM14 4Q14 3 15 3H18Q19 3 19 4V20Q19 21 18 21H15Q14 21 14 20Z"
);
stroke!(MINIMIZE, "M5 12H19");
stroke!(
    BACK_FIVE,
    "M4 9A9 9 0 1 1 4 16M4 4V9H9M14 9H10V12H12A2 2 0 0 1 12 16H10"
);
stroke!(
    FORWARD_FIVE,
    "M20 9A9 9 0 1 0 20 16M20 4V9H15M14 9H10V12H12A2 2 0 0 1 12 16H10"
);
stroke!(FULL, "M3 9V4H9M15 4H21V9M3 15V20H9M15 20H21V15");
stroke!(
    PIP,
    "M2 6Q2 4 4 4H20Q22 4 22 6V18Q22 20 20 20H4Q2 20 2 18ZM12 11H19V17H12Z"
);
stroke!(RESTORE, "M9 4V9H3M21 9H15V4M9 20V15H3M21 15H15V20");
stroke!(
    SOUND,
    "M3 9H7L12 5V19L7 15H3ZM16 8.8Q19 12 16 15.2M19 5.5Q25 12 19 18.5"
);
stroke!(
    SILENT,
    "M3 9H7L12 5V19L7 15H3ZM16 9.5L21 14.5M21 9.5L16 14.5"
);
stroke!(
    LOOP,
    "M3 11V9Q3 5.5 7 5.5H18M15 2.5L18.5 5.5L15 8.5M21 13V15Q21 18.5 17 18.5H6M9 15.5L5.5 18.5L9 21.5"
);
stroke!(
    INFO,
    "M21 12C21 24 3 24 3 12C3 0 21 0 21 12ZM12 11.5V16.5M12 7.5V8"
);
stroke!(
    KEYS,
    "M2 6.5Q2 5 3.5 5H20.5Q22 5 22 6.5V17.5Q22 19 20.5 19H3.5Q2 19 2 17.5ZM6 9H6.1M10 9H10.1M14 9H14.1M18 9H18.1M6 12H6.1M10 12H10.1M14 12H14.1M18 12H18.1M8 15H16"
);
stroke!(
    COMMENT,
    "M3 7Q3 4 6 4H18Q21 4 21 7V15Q21 18 18 18H13L9 21V18H6Q3 18 3 15ZM7 9H17M7 13H13"
);
stroke!(CROSS, "M6 6L18 18M18 6L6 18");
stroke!(CHECK, "M5 12L10 17L19 7");
stroke!(
    EXPLORE,
    "M22 12A10 10 0 1 1 2 12A10 10 0 1 1 22 12M16.7 7.3L13.5 13.5L7.3 16.7L10.5 10.5Z"
);
stroke!(
    GRID,
    "M3 3H10V10H3ZM14 3H21V10H14ZM3 14H10V21H3ZM14 14H21V21H14Z"
);
stroke!(CHART, "M5 21V14M12 21V3M19 21V8");
stroke!(
    STARS,
    "M3 21V19A6 6 0 0 1 9 13H11A6 6 0 0 1 17 19V21M14 7A4 4 0 1 1 6 7A4 4 0 1 1 14 7M17 3A4 4 0 0 1 17 11M18 14Q22 15 22 20"
);
stroke!(SAVE, "M5 21V5Q5 2 8 2H16Q19 2 19 5V21L12 17Z");
solid!(SAVED, "M5 21V5Q5 2 8 2H16Q19 2 19 5V21L12 17Z");
stroke!(HISTORY, "M3 5V10H8M3 10A9 9 0 1 1 4 16M12 7V12L15 15");
stroke!(
    APPEARANCE,
    "M12 3C1 3 -2 19 12 21Q15 21 14 18Q12 15 16 15C25 17 23 3 12 3ZM7 10V10.4M11 7V7.4M15 8V8.4M6 14V14.4"
);
stroke!(
    GEAR,
    "M9 5L10 2.5H14L15 5L17 6L20 5.5L22 9L20 11V13L22 15L20 18.5L17 18L15 19L14 21.5H10L9 19L7 18L4 18.5L2 15L4 13V11L2 9L4 5.5L7 6ZM15.5 12A3.5 3.5 0 1 1 8.5 12A3.5 3.5 0 1 1 15.5 12"
);
stroke!(
    SIDE,
    "M3 5Q3 3 5 3H19Q21 3 21 5V19Q21 21 19 21H5Q3 21 3 19ZM9 3V21"
);
stroke!(LEFT, "M15 5L8 12L15 19");
stroke!(RIGHT, "M9 5L16 12L9 19");
stroke!(
    SEARCH,
    "M17 10A7 7 0 1 1 3 10A7 7 0 1 1 17 10M15.2 15.2L21 21"
);
stroke!(MOON, "M20 15A9 9 0 0 1 9 4A9 9 0 1 0 20 15Z");
stroke!(
    SUN,
    "M16 12A4 4 0 1 1 8 12A4 4 0 1 1 16 12M12 2V4M12 20V22M2 12H4M20 12H22M5 5L6.5 6.5M17.5 17.5L19 19M5 19L6.5 17.5M17.5 6.5L19 5"
);
stroke!(
    EXTERNAL,
    "M14 3H21V10M21 3L11 13M10 5H5Q3 5 3 7V19Q3 21 5 21H17Q19 21 19 19V14"
);
solid!(
    NEXT,
    "M4 4Q4 3 5 3L17 11Q18 12 17 13L5 21Q4 21 4 20ZM18 4H21V20H18Z"
);
solid!(
    PREV,
    "M20 4Q20 3 19 3L7 11Q6 12 7 13L19 21Q20 21 20 20ZM6 4H3V20H6Z"
);
solid!(
    LOGO,
    "M3 4H5V20H3ZM9 4Q9 2 11 3L22 11Q23 12 22 13L11 21Q9 22 9 20Z"
);
