use super::State;
use rune::TextEdit;
use std::{collections::HashSet, rc::Rc};
use yingke_core::Show;
use yingke_hongguo::{Category, Chart, Page, People, Query};
use yingke_store::Write;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub enum Route {
    #[default]
    Home,
    Library(Category, String, u32),
    Charts(Chart, u32),
    Stars(People, u32),
    Actor(String, u32),
    Search(String, u32),
    Detail(String),
    Saved,
    History,
    Themes,
    Settings,
    Keys,
    Player,
}
impl Route {
    fn query(&self) -> Option<Query> {
        match self {
            Self::Home => Some(Query::Home),
            Self::Library(c, g, p) => Some(Query::Category(*c, g.clone(), *p)),
            Self::Charts(c, p) => Some(Query::Rank(*c, *p)),
            Self::Actor(id, p) => Some(Query::Actor(id.clone(), *p)),
            Self::Stars(g, p) => Some(Query::Stars(*g, *p)),
            Self::Search(s, p) if !s.is_empty() => Some(Query::Search(s.clone(), *p)),
            Self::Detail(id) => Some(Query::Detail(id.clone())),
            _ => None,
        }
    }
    pub fn page(&self) -> u32 {
        match self {
            Self::Library(_, _, p)
            | Self::Charts(_, p)
            | Self::Search(_, p)
            | Self::Actor(_, p)
            | Self::Stars(_, p) => *p,
            _ => 1,
        }
    }
    pub fn numbered(&self, p: u32) -> Self {
        match self {
            Self::Library(c, g, _) => Self::Library(*c, g.clone(), p),
            Self::Charts(c, _) => Self::Charts(*c, p),
            Self::Actor(id, _) => Self::Actor(id.clone(), p),
            Self::Stars(g, _) => Self::Stars(*g, p),
            Self::Search(q, _) => Self::Search(q.clone(), p),
            _ => self.clone(),
        }
    }
}

impl State {
    pub fn go(&mut self, to: Route) {
        if self.route != to && self.route != Route::Player {
            self.back.push(self.route.clone());
            if self.back.len() > 48 {
                self.back.remove(0);
            }
            self.forward.clear();
        }
        self.move_to(to);
    }
    pub fn previous(&mut self) {
        if self.route == Route::Player {
            let route = self.back.pop().unwrap_or_default();
            self.move_to(route);
        } else if let Some(to) = self.back.pop() {
            self.forward.push(self.route.clone());
            self.move_to(to)
        } else if self.route != Route::Home {
            self.move_to(Route::Home)
        }
    }
    pub fn next(&mut self) {
        if let Some(to) = self.forward.pop() {
            self.back.push(self.route.clone());
            self.move_to(to)
        }
    }
    fn move_to(&mut self, to: Route) {
        self.options.watch = None;
        if self.route == Route::Player && to != Route::Player {
            self.stop_player();
        }
        self.route = to;
        if let Route::Search(q, _) = &self.route {
            self.search = TextEdit::new(q);
        } else if !matches!(self.route, Route::Detail(_) | Route::Actor(..)) {
            self.search = TextEdit::new("");
        }
        self.block = 0;
        self.batch = 0;
        self.banner = 0;
        self.drawer = false;
        self.recent_open = false;
        self.expanded = false;
        self.editing_dark_theme = None;
        self.show_all = false;
        self.delete_all = false;
        self.sort = false;
        self.reload(false);
    }
    pub fn reload(&mut self, force: bool) {
        self.generation += 1;
        self.loading = false;
        self.error = None;
        if let Some(net) = &mut self.net {
            net.cancel();
            net.trim();
        }
        let cached = self.pages.get(&self.route);
        self.page = cached.cloned().unwrap_or_default();
        if !force && cached.is_some() {
            return;
        }
        if let Some(q) = self.route.query()
            && let Some(net) = &mut self.net
        {
            self.loading = true;
            net.page(self.generation, q);
        }
    }

    pub fn clear_cache(&mut self) {
        self.pages.clear();
        if let Some(net) = &mut self.net {
            net.clear();
        }
    }

    pub(super) fn install_page(&mut self, page: Page) {
        for item in &page.related {
            self.lib
                .shows
                .entry(item.id.clone())
                .or_insert_with(|| item.clone());
        }
        for item in page.items.iter().chain(&page.banners) {
            let known = self.lib.shows.get(&item.id);
            if matches!(&self.route, Route::Detail(id) if id == &item.id)
                || known.is_none_or(|r| {
                    r.episodes.is_empty()
                        && (!item.people.is_empty()
                            || (r.people.is_empty() && r.total <= item.total))
                })
            {
                self.lib.shows.insert(item.id.clone(), item.clone());
                if self.lib.favorites.contains(&item.id) || matches!(self.route, Route::Detail(_)) {
                    self.record(item);
                }
            }
        }
        if self.options.metrics {
            eprintln!(
                "source={:?} entries={} actors={} more={} episodes={}",
                page.source,
                page.items.len(),
                page.actors.len(),
                page.more,
                page.items.first().map_or(0, |x| x.episodes.len())
            );
            eprintln!(
                "catalogue ok items={} hero={}",
                page.items.len(),
                page.banners.len()
            )
        }
        self.page = Rc::new(page);
        if self.pages.len() >= 28 {
            self.pages.clear();
        }
        let incomplete = matches!(self.route, Route::Detail(_))
            && self
                .page
                .items
                .first()
                .is_none_or(|show| !show.episodes_complete());
        if incomplete {
            self.pages.remove(&self.route);
        } else {
            self.pages.insert(self.route.clone(), self.page.clone());
        }
        if let Route::Detail(id) = &self.route
            && let Some(watch) = self.options.watch.take()
        {
            self.remote_start(&id.clone(), watch);
        }
    }

    pub(super) fn install_sibling(&mut self, other: Show) -> bool {
        let Some(root) = self.page.items.first() else {
            return false;
        };
        if root.group.is_none() || root.group != other.group || root.id == other.id {
            return false;
        }
        // Save the one verified sibling's poster before dropping its
        // short-lived query parameters from the durable summary.
        if let Some(net) = &mut self.net {
            net.image(&other.cover, true);
        }
        self.record(&other);
        self.lib.shows.insert(other.id.clone(), other);
        true
    }

    pub fn update_recent_menu(&mut self) {
        self.recent_open = self.search.text.is_empty() && !self.lib.recent.is_empty();
    }
    pub fn submit_search(&mut self, q: &str) {
        self.recent_open = false;
        if let Some(id) = yingke_hongguo::series_input(q) {
            self.go(Route::Detail(id));
            return;
        }
        if q.contains("://") || q.trim_start().starts_with('/') {
            self.notify("请粘贴红果详情页或播放页链接。");
            return;
        }
        let query: String = q
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(80)
            .collect();
        if query.is_empty() {
            return;
        }
        self.lib.remember_search(&query);
        let _ = self.store.submit(Write::Recent(self.lib.recent.clone()));
        if matches!(&self.route, Route::Search(term, 1) if *term == query) {
            self.search = TextEdit::new(&query);
            if !self.loading && (self.error.is_some() || !self.page.note.is_empty()) {
                self.reload(true)
            }
        } else if matches!(self.route, Route::Search(..)) {
            self.move_to(Route::Search(query, 1))
        } else {
            self.go(Route::Search(query, 1))
        }
    }
    pub fn forget_search(&mut self, keyword: Option<&str>) {
        self.lib
            .recent
            .retain(|v| keyword.is_some_and(|key| v != key));
        self.update_recent_menu();
        let _ = self.store.submit(Write::Recent(self.lib.recent.clone()));
    }

    pub fn list(&self) -> Vec<&Show> {
        let mut items = match &self.route {
            Route::Saved => self
                .lib
                .favorites
                .iter()
                .filter_map(|id| self.lib.shows.get(id))
                .collect(),
            Route::History => self
                .lib
                .watched()
                .iter()
                .filter_map(|id| self.lib.shows.get(id))
                .collect(),
            Route::Search(q, p)
                if !q.is_empty()
                    && *p == 1
                    && (!self.page.note.is_empty() || self.error.is_some()) =>
            {
                let mut result = self.page.items.iter().collect::<Vec<_>>();
                let mut seen = result.iter().map(|x| &x.id).collect::<HashSet<_>>();
                let mut more = self
                    .lib
                    .shows
                    .values()
                    .filter(|s| s.matches(q) && seen.insert(&s.id))
                    .collect::<Vec<_>>();
                more.sort_by_key(|s| (!s.title.starts_with(q), s.title.as_str()));
                result.extend(more);
                result
            }
            _ => self.page.items.iter().collect::<Vec<_>>(),
        };
        if self.sort {
            items.sort_by_key(|s| std::cmp::Reverse(s.total))
        }
        items
    }
}
