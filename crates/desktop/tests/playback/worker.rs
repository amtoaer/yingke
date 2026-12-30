use super::{Process, server::Server, worker_path};
use anyhow::{Result, bail, ensure};
use std::{
    os::{fd::OwnedFd, unix::net::UnixStream},
    process::Stdio,
    time::{Duration, Instant},
};
use yingke_core::{
    Media,
    ipc::{self, Command, Decoder, Event, Message, Start, VideoOutput},
};

struct Peer {
    stream: UnixStream,
    session: u64,
}

impl Peer {
    fn send(&mut self, command: Command) -> Result<()> {
        Ok(ipc::send(
            &mut self.stream,
            &Message::new(self.session, command),
        )?)
    }

    fn wait(&mut self, matches: impl Fn(&Event) -> bool) -> Result<Event> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let timeout = deadline
                .checked_duration_since(Instant::now())
                .ok_or_else(|| anyhow::anyhow!("worker timeout"))?;
            self.stream.set_read_timeout(Some(timeout))?;
            let msg = ipc::recv::<Event>(&mut self.stream)?;
            if msg.session < self.session {
                continue;
            }
            assert_eq!(msg.session, self.session);
            if matches(&msg.body) {
                return Ok(msg.body);
            }
            if matches!(
                msg.body,
                Event::Error(_) | Event::SourceError(_) | Event::End
            ) {
                bail!("unexpected worker event {:?}", msg.body)
            }
        }
    }

    fn clock(&mut self, at: f64) -> Result<()> {
        let event = self
            .wait(|e| matches!(e, Event::Position { seconds, audio: Some(_) } if *seconds >= at))?;
        if let Event::Position {
            seconds,
            audio: Some(audio),
        } = event
        {
            ensure!(
                (seconds - audio).abs() < 1.1,
                "clock {seconds}, audio {audio}"
            );
        }
        Ok(())
    }
}

fn spawn(server: &Server) -> Result<(Peer, Process)> {
    let binary = std::env::var_os("TEST_WORKER")
        .map(Into::into)
        .unwrap_or_else(worker_path);
    let (stream, stdout) = UnixStream::pair()?;
    let child = Process(
        server
            .command(&binary)
            .arg("--worker")
            .stdout(Stdio::from(OwnedFd::from(stdout)))
            .spawn()?,
    );
    let peer = Peer {
        stream,
        session: 38,
    };
    Ok((peer, child))
}

fn start(server: &Server, name: &str, position: f64, pause: bool) -> Start {
    Start {
        source: Media::Https(format!(
            "https://127.0.0.1:{}/clip.mp4?fixture-ref={name}",
            server.port
        )),
        output: VideoOutput::Test,
        decoder: Decoder::Software,
        position,
        pause,
        speed: 1.,
        volume: 45.,
        muted: true,
        null_audio: true,
    }
}

#[test]
#[ignore = "requires libmpv and OpenSSL"]
fn playlist() -> Result<()> {
    let server = Server::new(Default::default())?;
    let (mut peer, mut child) = spawn(&server)?;
    peer.send(Command::Open(start(&server, "first", 6.25, false)))?;
    peer.clock(6.5)?;
    peer.send(Command::QueueNext(Media::Https("invalid".into())))?;
    peer.send(Command::QueueNext(
        start(&server, "cancelled", 0., false).source,
    ))?;
    peer.send(Command::CancelNext)?;
    for name in ["second", "third"] {
        let next = start(&server, name, 0., false);
        peer.send(Command::QueueNext(next.source.clone()))?;
        peer.send(Command::Seek(22.))?;
        peer.wait(|e| matches!(e, Event::End))?;
        let key = format!("item {name}");
        let deadline = Instant::now() + Duration::from_secs(2);
        while server.count(&key) == 0 {
            ensure!(
                Instant::now() < deadline,
                "mpv did not start {name} before Advance"
            );
            super::sleep(10);
        }
        peer.session += 1;
        peer.send(Command::Advance(next))?;
        peer.wait(|e| matches!(e, Event::Loaded))?;
        let first = peer.wait(|e| matches!(e, Event::Position { .. }))?;
        assert!(
            matches!(first, Event::Position { seconds, .. } if seconds < 1.),
            "{first:?}"
        );
        peer.clock(0.4)?;
        assert_eq!(server.count(&key), 1);
    }
    peer.send(Command::Seek(23.5))?;
    peer.wait(|e| matches!(e, Event::End))?;
    let late = start(&server, "late", 0., false);
    peer.send(Command::QueueNext(late.source.clone()))?;
    peer.session += 1;
    peer.send(Command::Advance(late))?;
    peer.clock(0.4)?;
    assert_eq!(server.count("item late"), 1);
    peer.send(Command::Stop)?;
    child.finish()
}

#[test]
#[ignore = "requires libmpv and OpenSSL"]
fn ipc() -> Result<()> {
    let server = Server::new(Default::default())?;
    for initial in [0., 6.25] {
        let (mut peer, mut child) = spawn(&server)?;
        let open = |position, pause| Command::Open(start(&server, "worker", position, pause));
        peer.send(open(initial, false))?;
        peer.wait(|e| matches!(e, Event::Loaded))?;
        peer.clock(initial + 0.3)?;
        ipc::send(&mut peer.stream, &Message::new(37, Command::Stop))?;
        peer.send(Command::Pause(true))?;
        peer.wait(|e| matches!(e, Event::Pause(true)))?;
        for cmd in [
            Command::Seek(11.),
            Command::Volume(35.),
            Command::Speed(1.5),
            Command::Pause(false),
        ] {
            peer.send(cmd)?;
        }
        peer.clock(11.)?;
        if initial > 0. {
            peer.send(Command::Seek(22.))?;
            peer.wait(|e| matches!(e, Event::End))?;
        } else {
            peer.send(Command::Unload)?;
        }
        peer.session += 1;
        peer.send(open(1., true))?;
        for stale in [Command::Stop, open(initial, false)] {
            ipc::send(&mut peer.stream, &Message::new(38, stale))?;
        }
        peer.wait(|e| matches!(e, Event::Loaded))?;
        let first = peer.wait(|e| matches!(e, Event::Position { .. }))?;
        assert!(
            matches!(first, Event::Position{seconds,..} if (0.8..1.5).contains(&seconds)),
            "{first:?}"
        );
        peer.send(Command::Pause(false))?;
        peer.clock(1.6)?;
        for start in [18., 8., 0.] {
            peer.send(Command::Unload)?;
            peer.session += 1;
            peer.send(open(start, false))?;
        }
        peer.wait(|e| matches!(e, Event::Loaded))?;
        let first = peer.wait(|e| matches!(e, Event::Position { .. }))?;
        assert!(
            matches!(first, Event::Position{seconds,..} if seconds < 1.),
            "{first:?}"
        );
        peer.clock(0.4)?;
        peer.send(Command::Stop)?;
        child.finish()?;
    }
    assert!(server.count("range") > 0);
    Ok(())
}
