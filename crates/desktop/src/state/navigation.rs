use super::State;
use rune::TextEdit;
use std::{collections::HashSet, rc::Rc};
use yingke_core::{Person, Show};
use yingke_hongguo::{Category, Chart, Feed, Page, Query};
use yingke_store::Write;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub enum Route {
    #[default]
    Home,
    Library(Category, String),
    Charts(Chart),
    Stars,
    Actor(String),
    Search(String),
    Detail(String),
    Saved,
    History,
    Themes,
    Settings,
    Keys,
    Player,
}
impl Route {
    fn query(&self, number: u32) -> Option<Query> {
        Some(match self {
            Self::Home if number == 1 => Query::Home,
            Self::Library(c, g) => Query::Category(*c, g.clone(), number),
            Self::Charts(c) => Query::Rank(*c, number),
            Self::Actor(id) => Query::Actor(id.clone(), number),
            Self::Stars => Query::Stars(number),
            Self::Search(s) if !s.is_empty() => Query::Search(s.clone(), number),
            Self::Detail(id) if number == 1 => Query::Detail(id.clone()),
            _ => return None,
        })
    }

    pub fn is_list(&self) -> bool {
        matches!(
            self,
            Self::Library(..)
                | Self::Charts(_)
                | Self::Actor(_)
                | Self::Stars
                | Self::Search(_)
                | Self::Saved
                | Self::History
        )
    }
}

pub enum Tail {
    Idle,
    Loading,
    Failed(String),
}

pub(super) struct CachedPage {
    page: Rc<Page>,
    number: u32,
    offset: f32,
    sort: bool,
}

pub(super) enum ListItem {
    Page(usize),
    Local(String),
}

fn retain_new<T>(previous: &[T], items: &mut Vec<T>, id: impl Fn(&T) -> &str) {
    let existing = previous.iter().map(&id).collect::<HashSet<_>>();
    let mut seen = HashSet::new();
    items.retain(|item| !existing.contains(id(item)) && seen.insert(id(item).to_owned()));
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
        self.move_to(to, false);
    }
    pub fn previous(&mut self) {
        if self.route == Route::Player {
            let route = self.back.pop().unwrap_or_default();
            self.move_to(route, true);
        } else if let Some(to) = self.back.pop() {
            self.forward.push(self.route.clone());
            self.move_to(to, true)
        } else if self.route != Route::Home {
            self.move_to(Route::Home, true)
        }
    }
    pub fn next(&mut self) {
        if let Some(to) = self.forward.pop() {
            self.back.push(self.route.clone());
            self.move_to(to, true)
        }
    }
    fn move_to(&mut self, to: Route, restore: bool) {
        if let Some(saved) = self.pages.get_mut(&self.route) {
            saved.offset = self.scroll_y;
            saved.sort = self.sort;
        }
        self.options.watch = None;
        if self.route == Route::Player && to != Route::Player {
            self.stop_player();
        }
        self.route = to;
        if let Route::Search(q) = &self.route {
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
        let saved = self.pages.peek(&self.route).filter(|_| restore);
        self.sort = saved.is_some_and(|p| p.sort);
        let offset = saved.map(|p| p.offset).filter(|&y| y > 0.);
        self.reload(false);
        self.restore_y = offset;
    }
    pub fn reload(&mut self, force: bool) {
        self.generation += 1;
        self.view_id = self.generation;
        self.scroll_y = 0.;
        self.restore_y = None;
        self.tail = Tail::Idle;
        self.loading = false;
        self.error = None;
        if let Some(net) = &mut self.net {
            net.cancel();
            net.trim();
        }
        let cached = self.pages.get(&self.route);
        self.page = cached.map(|saved| saved.page.clone()).unwrap_or_default();
        self.number = cached.map_or(1, |saved| saved.number);
        let reuse = !force && cached.is_some();
        self.update_rows();
        if reuse {
            return;
        }
        if let Some(q) = self.route.query(1)
            && let Some(net) = &mut self.net
        {
            self.loading = true;
            net.page(self.generation, q, None);
        } else if matches!(self.route, Route::Saved | Route::History) {
            self.cache_page();
        }
    }

    pub fn load_more(&mut self) {
        if let Some(q) = self.begin_more()
            && let Some(net) = &mut self.net
        {
            net.page(self.generation, q, Some(self.page.source));
        }
    }

    pub(super) fn begin_more(&mut self) -> Option<Query> {
        if self.loading
            || self.error.is_some()
            || !self.page.more
            || matches!(self.tail, Tail::Loading)
        {
            return None;
        }
        let query = self.route.query(self.number + 1)?;
        self.generation += 1;
        self.tail = Tail::Loading;
        Some(query)
    }

    fn cache_page(&mut self) {
        self.pages.put(
            self.route.clone(),
            CachedPage {
                page: self.page.clone(),
                number: self.number,
                offset: self.scroll_y,
                sort: self.sort,
            },
        );
    }

    pub fn clear_cache(&mut self) {
        self.pages.clear();
        if let Some(net) = &mut self.net {
            net.clear();
        }
    }

    pub(super) fn install_page(&mut self, mut page: Page) {
        let append = matches!(self.tail, Tail::Loading);
        self.tail = Tail::Idle;
        self.number = if append { self.number + 1 } else { 1 };
        if self.route == Route::Stars {
            let old = if append {
                self.page.actors.as_slice()
            } else {
                &[]
            };
            retain_new(old, &mut page.actors, |p| &p.id);
            page.more &= !page.actors.is_empty();
        } else if self.route.is_list() {
            let old = if append {
                self.page.items.as_slice()
            } else {
                &[]
            };
            retain_new(old, &mut page.items, |x| &x.id);
            page.more &= !page.items.is_empty() && self.number < 100;
        }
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
        self.pages.pop(&self.route);
        if append {
            let previous = Rc::make_mut(&mut self.page);
            previous.more = page.more;
            if !page.note.is_empty() {
                previous.note = page.note;
            }
            if self.route == Route::Stars {
                previous.actors.extend(page.actors);
            } else {
                previous.items.extend(page.items);
                if let Some(total) = page.actor_total {
                    previous.actor_total = Some(total);
                }
            }
        } else {
            self.page = Rc::new(page);
        }
        self.update_rows();
        let incomplete = matches!(self.route, Route::Detail(_))
            && self
                .page
                .items
                .first()
                .is_none_or(|show| !show.episodes_complete());
        if !incomplete {
            self.cache_page();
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
        if matches!(&self.route, Route::Search(term) if *term == query) {
            self.search = TextEdit::new(&query);
            if !self.loading && (self.error.is_some() || !self.page.note.is_empty()) {
                self.reload(true)
            }
        } else if matches!(self.route, Route::Search(..)) {
            self.move_to(Route::Search(query), false)
        } else {
            self.go(Route::Search(query))
        }
    }
    pub fn forget_search(&mut self, keyword: Option<&str>) {
        self.lib
            .recent
            .retain(|v| keyword.is_some_and(|key| v != key));
        self.update_recent_menu();
        let _ = self.store.submit(Write::Recent(self.lib.recent.clone()));
    }

    pub fn update_rows(&mut self) {
        self.rows.clear();
        self.search_people.clear();
        if let Route::Search(term) = &self.route
            && !term.is_empty()
        {
            let mut seen = HashSet::new();
            self.search_people.extend(
                self.lib
                    .shows
                    .values()
                    .flat_map(|x| &x.people)
                    .filter(|p| p.name.contains(term) && seen.insert(&p.id))
                    .cloned(),
            );
            self.search_people.sort_by(|a, b| a.name.cmp(&b.name));
        }
        match &self.route {
            Route::Saved | Route::History => {
                let ids = if self.route == Route::Saved {
                    self.lib.favorites.clone()
                } else {
                    self.lib.watched()
                };
                self.rows.extend(
                    ids.into_iter()
                        .filter(|id| self.lib.shows.contains_key(id))
                        .map(ListItem::Local),
                );
            }
            Route::Library(..) | Route::Actor(_) | Route::Search(_) => {
                let indices = 0..self.page.items.len();
                if self.sort {
                    let mut order: Vec<_> = indices.collect();
                    order.sort_by_key(|&i| std::cmp::Reverse(self.page.items[i].total));
                    self.rows.extend(order.into_iter().map(ListItem::Page));
                } else {
                    self.rows.extend(indices.map(ListItem::Page));
                }
                if let Route::Search(q) = &self.route
                    && !q.is_empty()
                    && (self.page.source == Feed::Cached || self.error.is_some())
                {
                    let seen = self
                        .page
                        .items
                        .iter()
                        .map(|x| &x.id)
                        .collect::<HashSet<_>>();
                    let mut more = self
                        .lib
                        .shows
                        .values()
                        .filter(|s| s.matches(q) && !seen.contains(&s.id))
                        .collect::<Vec<_>>();
                    more.sort_by_key(|s| (!s.title.starts_with(q), s.title.as_str()));
                    self.rows
                        .extend(more.into_iter().map(|s| ListItem::Local(s.id.clone())));
                }
            }
            _ => {}
        }
    }

    pub fn people(&self) -> &[Person] {
        if matches!(self.route, Route::Search(_)) {
            &self.search_people
        } else {
            &self.page.actors
        }
    }

    pub fn list_len(&self) -> usize {
        self.rows.len()
    }

    pub fn list_item(&self, index: usize) -> &Show {
        match &self.rows[index] {
            ListItem::Page(i) => &self.page.items[*i],
            ListItem::Local(id) => &self.lib.shows[id],
        }
    }
}
