use crate::Media;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::io::{self, Read, Write};
const VERSION: u8 = 2;
const MAX: usize = 128 * 1024;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Decoder {
    #[default]
    Auto,
    Vulkan,
    Nvdec,
    Vaapi,
    Software,
}
impl Decoder {
    pub const ALL: [Self; 5] = [
        Self::Auto,
        Self::Vulkan,
        Self::Nvdec,
        Self::Vaapi,
        Self::Software,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "自动",
            Self::Vulkan => "Vulkan Video",
            Self::Nvdec => "NVDEC",
            Self::Vaapi => "VA-API",
            Self::Software => "软件解码",
        }
    }
    pub fn option(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Vulkan => "vulkan",
            Self::Nvdec => "nvdec",
            Self::Vaapi => "vaapi",
            Self::Software => "no",
        }
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub enum VideoOutput {
    Embed,
    Window,
    Test,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Start {
    pub source: Media,
    pub output: VideoOutput,
    pub decoder: Decoder,
    pub position: f64,
    pub pause: bool,
    pub speed: f64,
    pub volume: f64,
    pub muted: bool,
    pub null_audio: bool,
}
#[derive(Serialize, Deserialize)]
pub enum Command {
    Open(Start),
    QueueNext(Media),
    CancelNext,
    Advance(Start),
    Pause(bool),
    Seek(f64),
    Volume(f64),
    Mute(bool),
    Speed(f64),
    Unload,
    Stop,
}
#[derive(Serialize, Deserialize, Debug)]
pub enum Event {
    Loaded,
    Position {
        seconds: f64,
        audio: Option<f64>,
    },
    Pause(bool),
    Duration(f64),
    Format {
        hw: String,
        pixel: String,
        width: u32,
        height: u32,
    },
    Dropped(i64),
    End,
    SourceError(String),
    Error(String),
}
#[derive(Serialize, Deserialize, Debug)]
pub struct Message<T> {
    version: u8,
    pub session: u64,
    pub body: T,
}
impl<T> Message<T> {
    pub fn new(session: u64, body: T) -> Self {
        Self {
            version: VERSION,
            session,
            body,
        }
    }
}
pub fn send<T: Serialize>(to: &mut impl Write, msg: &Message<T>) -> io::Result<()> {
    let bytes = serde_json::to_vec(msg)?;
    if bytes.len() > MAX {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "message too large",
        ));
    }
    to.write_all(&(bytes.len() as u32).to_be_bytes())?;
    to.write_all(&bytes)?;
    to.flush()
}
pub fn recv<T: DeserializeOwned>(from: &mut impl Read) -> io::Result<Message<T>> {
    let mut header = [0u8; 4];
    from.read_exact(&mut header)?;
    let n = u32::from_be_bytes(header) as usize;
    if n > MAX {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "message too large",
        ));
    }
    let mut buf = vec![0; n];
    from.read_exact(&mut buf)?;
    let m: Message<T> = serde_json::from_slice(&buf)?;
    if m.version != VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "worker version mismatch",
        ));
    }
    Ok(m)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frame_limits() {
        assert!(recv::<Command>(&mut &u32::MAX.to_be_bytes()[..]).is_err());
        let mut buffer = vec![];
        send(&mut buffer, &Message::new(999, Command::Pause(true))).unwrap();
        let m = recv::<Command>(&mut &buffer[..]).unwrap();
        assert!(matches!(m.body, Command::Pause(true)));
        assert_eq!(m.session, 999);
    }
}
