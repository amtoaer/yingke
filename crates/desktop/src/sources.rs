//! Desktop composition root for the optional authorized catalogue.
//! See docs/INTEGRATION.md for the JSON and in-process paths.
use yingke_hongguo::{Api, Error};

pub(crate) type Service = yingke_hongguo::Service<Api>;

pub(crate) fn connect(root: Option<&str>, isolated: bool) -> Result<Service, Error> {
    let app = root.map(Api::new).transpose()?;
    Service::with_source(app, isolated)
}
