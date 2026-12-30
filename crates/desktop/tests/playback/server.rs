//! The desktop fixture and the unmodified worker both fetch the reel over HTTPS.
use anyhow::{Result, ensure};
use http_body_util::Full;
use hyper::{Request, Response, body::Bytes, server::conn::http1, service::service_fn};
use hyper_util::rt::TokioIo;
use std::{
    collections::HashMap,
    fs,
    path::Path,
    process::Command,
    sync::{Arc, Mutex},
};
use tempfile::TempDir;
use tokio::{net::TcpListener, runtime::Runtime};
use tokio_rustls::{
    TlsAcceptor,
    rustls::{
        ServerConfig,
        pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
    },
};
use yingke_core::{Comment, Episode, Media, Person, Show};
use yingke_hongguo::{Feed, Page, Query};

pub const SID: &str = "9000000000000000001";
pub const LONG: &str = "9000000000000000079";
pub const SAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/暮色列车.mp4");

#[derive(Clone, Copy, Default)]
pub enum Fault {
    #[default]
    None,
    Restricted,
    MediaDenied,
}

#[derive(Default)]
struct Counts(Mutex<HashMap<String, u32>>);
impl Counts {
    fn hit(&self, key: &str) -> u32 {
        let mut counts = self.0.lock().unwrap();
        let n = counts.entry(key.into()).or_default();
        *n += 1;
        *n
    }
}

pub struct Server {
    _runtime: Runtime,
    pub dir: TempDir,
    pub port: u16,
    counts: Arc<Counts>,
}

impl Server {
    pub fn new(fault: Fault) -> Result<Self> {
        Self::with_media(fault, Path::new(SAMPLE), None)
    }

    pub fn with_media(fault: Fault, file: &Path, alt: Option<&Path>) -> Result<Self> {
        let dir = tempfile::Builder::new()
            .prefix("yingke-test.")
            .tempdir_in("/tmp")?;
        let tls = certificate(dir.path())?;
        let state = Arc::new(Reel {
            file: fs::read(file)?.into(),
            alt: alt.map(fs::read).transpose()?.map(Bytes::from),
            counts: Arc::default(),
            fault,
        });
        let counts = state.counts.clone();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?;
        let listener = runtime.block_on(TcpListener::bind(("127.0.0.1", 0)))?;
        let port = listener.local_addr()?.port();
        runtime.spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let state = state.clone();
                let tls = tls.clone();
                tokio::spawn(async move {
                    if let Ok(stream) = tls.accept(socket).await {
                        let service = service_fn(|req| std::future::ready(state.serve(req)));
                        // A seek or cancelled prefetch may close the stream mid-response.
                        let _ = http1::Builder::new()
                            .serve_connection(TokioIo::new(stream), service)
                            .await;
                    }
                });
            }
        });
        Ok(Self {
            _runtime: runtime,
            dir,
            port,
            counts,
        })
    }

    pub fn count(&self, key: &str) -> u32 {
        self.counts
            .0
            .lock()
            .unwrap()
            .get(key)
            .copied()
            .unwrap_or_default()
    }

    pub fn command(&self, bin: &Path) -> Command {
        let mut cmd = Command::new(bin);
        for name in [
            "http_proxy",
            "HTTP_PROXY",
            "https_proxy",
            "HTTPS_PROXY",
            "all_proxy",
            "ALL_PROXY",
        ] {
            cmd.env_remove(name);
        }
        cmd.env("SSL_CERT_FILE", self.dir.path().join("root.pem"))
            .env("no_proxy", "127.0.0.1")
            .env("NO_PROXY", "127.0.0.1")
            .env("YINGKE_FIXTURE_PORT", self.port.to_string());
        cmd
    }
}

fn certificate(dir: &Path) -> Result<TlsAcceptor> {
    let openssl = |args: &str| -> Result<()> {
        let out = Command::new("openssl")
            .current_dir(dir)
            .args(args.split_ascii_whitespace())
            .output()?;
        ensure!(
            out.status.success(),
            "openssl: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        Ok(())
    };
    openssl("req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -noenc -days 1
        -subj /CN=yingke-test-root -addext basicConstraints=critical,CA:TRUE -keyout root.key -out root.pem")?;
    openssl(
        "req -new -newkey ec -pkeyopt ec_paramgen_curve:P-256 -noenc
        -subj /CN=localhost -keyout server.key -out req.csr",
    )?;
    fs::write(
        dir.join("params"),
        "basicConstraints=critical,CA:FALSE\nsubjectAltName=IP:127.0.0.1\nextendedKeyUsage=serverAuth\n",
    )?;
    openssl(
        "x509 -req -in req.csr -CA root.pem -CAkey root.key
        -days 1 -extfile params -set_serial 2 -out leaf.pem",
    )?;
    let config = ServerConfig::builder_with_provider(Arc::new(
        tokio_rustls::rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()?
    .with_no_client_auth()
    .with_single_cert(
        vec![CertificateDer::from_pem_file(dir.join("leaf.pem"))?],
        PrivateKeyDer::from_pem_file(dir.join("server.key"))?,
    )?;
    Ok(TlsAcceptor::from(Arc::new(config)))
}

struct Reel {
    file: Bytes,
    alt: Option<Bytes>,
    counts: Arc<Counts>,
    fault: Fault,
}

type Reply = Response<Full<Bytes>>;
fn json(code: u16, body: impl serde::Serialize) -> Result<Reply> {
    Ok(Response::builder()
        .status(code)
        .header("content-type", "application/json")
        .body(Full::new(serde_json::to_vec(&body)?.into()))?)
}

impl Reel {
    fn serve(&self, req: Request<hyper::body::Incoming>) -> Result<Reply> {
        let uri = req.uri();
        let params: HashMap<_, _> =
            url::form_urlencoded::parse(uri.query().unwrap_or_default().as_bytes()).collect();
        let (route, id) = uri
            .path()
            .trim_start_matches('/')
            .split_once('/')
            .unwrap_or((&uri.path()[1..], ""));
        match route {
            "page" => json(200, self.page(serde_json::from_str(&params["q"])?)),
            "comments" => {
                let text = [
                    "好名字[笑哭]",
                    "看窗外[鼓掌][送花]",
                    "[爱心]灯亮了[偷笑]",
                    "到站了吗",
                    "这片晚霞真好看",
                    "下一站见",
                ];
                let items: Vec<_> = (0..18)
                    .map(|i| Comment {
                        at: 0.35 + i as f64 * 1.25,
                        text: format!("第 {id} 集 · {}", text[i % 6]),
                    })
                    .collect();
                json(200, items)
            }
            "play" => {
                self.counts.hit("play");
                self.counts.hit(&format!("quality {}", params["quality"]));
                let n = self.counts.hit(&format!("play {id}"));
                let status = match id {
                    "4" if n == 1 => 410,
                    "3" if matches!(self.fault, Fault::Restricted) => 423,
                    "5" => 403,
                    "6" => 429,
                    "79" => 404,
                    _ => 200,
                };
                json(status, n)
            }
            "clip.mp4" => {
                let key = &params["fixture-ref"];
                let n = self.counts.hit(&format!("item {key}"));
                if matches!(self.fault, Fault::MediaDenied) && n > 1 {
                    return json(429, ());
                }
                let file = if key.starts_with("2-") {
                    self.alt.as_ref().unwrap_or(&self.file)
                } else {
                    &self.file
                };
                let mut reply = Response::builder()
                    .header("content-type", "video/mp4")
                    .header("accept-ranges", "bytes");
                let mut data = file.clone();
                if let Some(range) = req.headers().get("range") {
                    let Some((start, end)) = range
                        .to_str()?
                        .strip_prefix("bytes=")
                        .and_then(|r| r.split_once('-'))
                    else {
                        return json(416, ());
                    };
                    let start = start.parse::<usize>()?;
                    let end = if end.is_empty() {
                        file.len() - 1
                    } else {
                        end.parse::<usize>()?.min(file.len() - 1)
                    };
                    if start > end {
                        return json(416, ());
                    }
                    self.counts.hit("range");
                    reply = reply.status(206).header(
                        "content-range",
                        format!("bytes {start}-{end}/{}", file.len()),
                    );
                    data = file.slice(start..=end);
                }
                Ok(reply.body(Full::new(data))?)
            }
            _ => json(404, ()),
        }
    }

    fn page(&self, query: Query) -> Page {
        let mut page = Page {
            source: Feed::Catalogue,
            ..Page::default()
        };
        let series = |(i, title): (usize, &str)| Show {
            id: (9_000_000_000_000_000_001_u64 + i as u64).to_string(),
            title: format!("{title} · 样片"),
            total: 6,
            tags: vec!["联调样片".into(), "短片".into()],
            intro: "自制场景，用于验证选集、弹幕、清晰度切换和观看进度。各集使用同一段动画。"
                .into(),
            ..Show::default()
        };
        let mut shows: Vec<_> = [
            "暮色列车",
            "晚风过站",
            "远方来信",
            "沿途的灯",
            "跨江夜行",
            "纸上星河",
        ]
        .into_iter()
        .enumerate()
        .map(series)
        .collect();
        let actors: Vec<_> = ["林夏", "季南", "路星", "齐光", "白露", "周朔"]
            .into_iter()
            .enumerate()
            .map(|(i, name)| Person {
                id: (9_000_000_000_000_000_301_u64 + i as u64).to_string(),
                name: name.into(),
                ..Person::default()
            })
            .collect();
        match query {
            Query::Detail(id) => {
                self.counts.hit("detail");
                let mut show = shows.remove(0);
                if id == LONG {
                    show.total = 79;
                }
                show.id = id;
                show.people = actors[..3].to_vec();
                for (actor, role) in show.people.iter_mut().zip(["列车长", "旅客", "站务员"])
                {
                    actor.role = role.into();
                }
                show.episodes = (1..=show.total)
                    .map(|number| Episode {
                        id: number.to_string(),
                        title: format!("第 {number} 集"),
                        source: Media::Catalogue { number },
                    })
                    .collect();
                page.items.push(show);
            }
            Query::Search(q, n) if q == "样片" => {
                self.counts.hit("search");
                let ids = if n == 1 { 0..36 } else { 35..43 };
                page.items = ids.map(|i| series((i, "长列表"))).collect();
                page.more = n == 1;
            }
            Query::Search(q, _) => {
                self.counts.hit("search");
                page.items = shows.into_iter().filter(|s| s.title.contains(&q)).collect();
            }
            Query::Category(_, tag, n) => {
                self.counts.hit("category");
                page.genres.push(("travel".into(), "旅途".into()));
                if tag == "travel" {
                    shows.truncate(2);
                }
                page.more = shows.len() > n as usize * 4;
                page.items = shows
                    .into_iter()
                    .skip((n as usize - 1) * 4)
                    .take(4)
                    .collect();
            }
            Query::Stars(..) => page.actors = actors,
            Query::Actor(..) => {
                page.actor = Some(actors[0].clone());
                page.actors = actors[1..3].to_vec();
                page.items = shows[..4].to_vec();
            }
            Query::Home | Query::Rank(..) => page.items = shows,
        }
        page
    }
}
