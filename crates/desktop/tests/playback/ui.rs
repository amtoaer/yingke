use super::{
    desktop::Desktop,
    field,
    server::{Fault, LONG, Server},
    sleep,
};
use anyhow::Result;

#[test]
#[ignore = "requires headless Sway"]
fn grouped_episodes() -> Result<()> {
    let desk = Desktop::start(Server::new(Fault::None)?, 1150)?;
    let mut app = desk.launch(&["--show", LONG])?;
    app.wait("source=Catalogue entries=1 .*episodes=79")?;
    sleep(2300);
    assert_eq!(desk.server.count("play"), 0);
    desk.pointer.click(424, 700)?;
    sleep(600);
    desk.pointer.click(790, 746)?;
    app.wait("stream unavailable session=1 ep=79 ")?;
    assert!(!app.close()?.contains("player open"));
    assert_eq!(desk.server.count("detail"), 1);
    assert_eq!(desk.server.count("play"), 1);
    assert_eq!(desk.server.count("play 79"), 1);
    Ok(())
}

#[test]
#[ignore = "requires headless Sway"]
fn catalogue() -> Result<()> {
    let desk = Desktop::new(Fault::None)?;
    let mut app = desk.launch(&["--catalog"])?;
    app.wait("source=Catalogue entries=4 actors=0 more=true")?;
    let page = "source=Catalogue entries=2 actors=0 more=false";
    app.wait(page)?;
    sleep(750);
    desk.pointer.click(330, 191)?;
    for _ in 0..50 {
        if app.log()?.matches(page).count() == 2 {
            break;
        }
        sleep(100);
    }
    assert_eq!(app.close()?.matches(page).count(), 2);
    assert_eq!(desk.server.count("category"), 3);
    let mut app = desk.launch(&["--stars"])?;
    app.wait("source=Catalogue entries=0 actors=6")?;
    sleep(1900);
    desk.pointer.click(310, 175)?;
    app.wait("source=Catalogue entries=4 actors=2")?;
    app.close()?;
    assert_eq!(desk.server.count("play"), 0);
    Ok(())
}

#[test]
#[ignore = "requires headless Sway"]
fn search_loads_more_on_scroll() -> Result<()> {
    let desk = Desktop::new(Fault::None)?;
    let mut app = desk.launch(&["--search", "样片"])?;
    app.wait("source=Catalogue entries=36 actors=0 more=true")?;
    sleep(1600);
    assert_eq!(desk.server.count("search"), 1);
    desk.pointer.motion(660, 440)?;
    desk.pointer.scroll(720.)?;
    app.wait("source=Catalogue entries=7 actors=0 more=false")?;
    desk.pointer.scroll(900.)?;
    sleep(500);
    app.close()?;
    assert_eq!(desk.server.count("search"), 2);
    assert_eq!(desk.server.count("play"), 0);
    Ok(())
}

#[test]
#[ignore = "requires headless Sway"]
fn search_and_select() -> Result<()> {
    let desk = Desktop::new(Fault::None)?;
    let mut app = desk.launch(&["--search", "暮色列车", "--paused"])?;
    app.wait("source=Catalogue entries=1 .*episodes=0")?;
    sleep(2200);
    desk.pointer.click(351, 279)?;
    app.wait("source=Catalogue entries=1 .*episodes=6")?;
    sleep(1000);
    assert_eq!(desk.server.count("play"), 0);
    desk.pointer.click(540, 704)?;
    app.direct(1, 4)?;
    desk.key("space")?;
    let first =
        app.wait("session=1 ep=4 .*audio=[0-9].*pause=false .*path=Direct .*frames=[1-9][0-9]+")?;
    desk.key("i")?;
    sleep(2200);
    let log = app.close()?;
    let last = log
        .lines()
        .rev()
        .find(|s| s.starts_with("player tick "))
        .unwrap();
    for k in ["pos", "audio", "frames"] {
        assert!(field(last, k)? > field(&first, k)?);
    }
    Ok(())
}

#[test]
#[ignore = "requires headless Sway"]
fn explicit_search() -> Result<()> {
    let desk = Desktop::new(Fault::None)?;
    let mut app = desk.launch(&["--catalog"])?;
    app.wait("source=Catalogue entries=4 actors=0 more=true")?;
    sleep(2000);
    let ctrl = |key| {
        desk.run(
            "wtype",
            &[
                "-s", "90", "-M", "ctrl", "-s", "80", "-k", key, "-s", "80", "-m", "ctrl", "-s",
                "100",
            ],
        )
    };
    ctrl("k")?;
    for (i, (first, last)) in [("暮色", "列车"), ("晚风", "过站")].into_iter().enumerate() {
        desk.run(
            "wtype",
            &["-s", "150", first, "-s", "650", last, "-s", "800"],
        )?;
        assert_eq!(desk.server.count("search"), i as u32);
        if i == 0 {
            desk.key("Return")?;
        } else {
            desk.pointer.click(948, 35)?;
        }
        sleep(700);
        assert_eq!(desk.server.count("search"), i as u32 + 1);
        desk.pointer.click(904, 35)?;
        sleep(450);
    }
    desk.pointer.click(620, 165)?;
    sleep(500);
    ctrl("k")?;
    ctrl("a")?;
    desk.run("wtype", &["-s", "150", "取消", "-s", "700"])?;
    desk.key("Escape")?;
    assert_eq!(
        app.close()?
            .matches("source=Catalogue entries=1 actors=0 more=false")
            .count(),
        2
    );
    assert_eq!(desk.server.count("search"), 2);
    let recent: String =
        desk.db()?
            .query_row("SELECT json FROM prefs WHERE key='recent'", [], |r| {
                r.get(0)
            })?;
    assert_eq!(
        serde_json::from_str::<Vec<String>>(&recent)?,
        ["暮色列车", "晚风过站"]
    );
    Ok(())
}
