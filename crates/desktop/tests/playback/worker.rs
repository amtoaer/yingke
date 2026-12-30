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

#[test]
#[ignore = "requires libmpv and OpenSSL"]
fn ipc() -> Result<()> {
    let server = Server::new(Default::default())?;
    let binary = std::env::var_os("TEST_WORKER")
        .map(Into::into)
        .unwrap_or_else(worker_path);
    for initial in [0., 6.25] {
        let (stream, stdout) = UnixStream::pair()?;
        let mut child = Process(
            server
                .command(&binary)
                .arg("--worker")
                .stdout(Stdio::from(OwnedFd::from(stdout)))
                .spawn()?,
        );
        let mut peer = Peer {
            stream,
            session: 38,
        };
        let open = |position, pause| {
            Command::Open(Start {
                source: Media::Https(format!(
                    "https://127.0.0.1:{}/clip.mp4?fixture-ref=worker",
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
            })
        };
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
