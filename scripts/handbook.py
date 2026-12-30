"""Produce the offline reading edition from the same Markdown and captured UI evidence.
Rebuilding needs python-markdown-it-py.
The generated HTML itself has no remote dependencies.
"""
import base64
from html import escape
import json
from pathlib import Path
import re
from urllib.parse import unquote

from markdown_it import MarkdownIt

DOCS = Path("docs")
TEMPLATE = Path("scripts/handbook.html")
EVIDENCE = DOCS / "evidence/0.2.0"
THEMES = json.loads(Path("assets/themes.json").read_text())
M = MarkdownIt("commonmark", {"html": False}).enable("table")
PAGES = [
    ("report", "验收结果", "REPORT.md"),
    ("sources", "来源核对", "SOURCES.md"),
    ("testing", "复现步骤", "TESTING.md"),
    ("readme", "使用说明", "../README.md"),
]
ROUTES = {file: "#" + slug for slug, _, file in PAGES}
ROUTES["README.md"] = "#readme"
ROUTES["REPORT.html"] = "#report"
GALLERY = [
    ("web-first", "红果官网 · 《家里家外》首集出画"),
    ("web-clock", "红果官网 · 首集音频时钟和硬解信息"),
    ("public-detail", "红果官网 · 搜索框按 ID 定位到详情"),
    ("web-resume", "红果官网 · 重新启动后恢复进度"),
    ("web-stopped", "红果官网 · 首集结束后第 2 集受限"),
    ("web-missing", "红果官网 · 第 4 集未列出"),
    ("business-playing", "本地联调 · 第 4 集、弹幕与时钟"),
    ("business-next", "本地联调 · 第 1 集播完进入第 2 集"),
    ("business-error-5", "本地联调 · 需要授权"),
    ("business-error-6", "本地联调 · 请求受限"),
]


def gallery():
    options, screenshots = [], []
    for i, (key, title) in enumerate(GALLERY):
        image = (EVIDENCE / (key + ".png")).read_bytes()
        assert image[:8] == b"\x89PNG\r\n\x1a\n"
        w, h = int.from_bytes(image[16:20]), int.from_bytes(image[20:24])
        payload = base64.b64encode(image).decode()
        options.append(f'<option value="{i}">{escape(title)}</option>')
        screenshots.append(
            f'<button type="button" class="capture" aria-label="放大查看，{escape(title)}" '
            f'aria-haspopup="dialog" {"hidden" if i else ""}><img loading="lazy" '
            f'alt="{escape(title)}" width="{w}" height="{h}" '
            f'src="data:image/png;base64,{payload}"></button>'
        )
    return ('<figure><figcaption><label for="capture">实测截图</label>'
            f'<select id="capture">{"".join(options)}</select></figcaption>'
            f'{"".join(screenshots)}</figure>'
            '<dialog aria-labelledby="shot-title"><form method="dialog">'
            '<strong id="shot-title"></strong><button type="button" id="close-preview">关闭</button>'
            '</form><div><img alt="" id="large"></div></dialog>')


def render(slug, file):
    text = (DOCS / file).read_text()
    if slug == "readme":
        # Link the packaged originals and keep raw HTML disabled in the offline edition.
        text = re.sub(r"!\[([^\]]+)\]\[[^\]]+\]", r"\1", text)
        text = re.sub(r"<details>\s*<summary>([^<]+)</summary>", r"### \1", text)
        text = text.replace("</details>", "")
    html = M.render(text)
    links = []
    def heading(m):
        label = re.sub("<[^>]*>", "", m[1])
        key = f"{slug}-{len(links)+1}"
        links.append((key, label))
        return f'<h2 id="{key}">{m[1]}</h2>'
    html = re.sub(r"<h2>(.*?)</h2>", heading, html)
    def href(m):
        url = m[1]
        if url.startswith("https://"):
            return f'href="{url}" rel="noopener noreferrer" target="_blank"'
        if url.startswith("#"):
            target = unquote(url[1:])
            for key, label in links:
                if label == target:
                    return f'href="#{key}"'
        if slug == "readme":
            url = url.removeprefix("docs/") if url.startswith("docs/") else "../" + url
        return f'href="{ROUTES.get(url, url)}"'
    html = re.sub(r'href="([^"]+)"', href, html)
    html = html.replace("<table>",'<div class="table" tabindex="0"><table>').replace("</table>","</table></div>")
    if slug == "report":
        html = html.replace("<h2 ", gallery() + "<h2 ", 1)
    return html, links


def build():
    nav, articles, palette, options = [], [], [], []
    for slug, label, file in PAGES:
        html, links = render(slug, file)
        sub = "".join(f'<a href="#{key}">{escape(name)}</a>' for key, name in links)
        nav.append(f'<div><a class="page" href="#{slug}">{label}</a>'
                   f'<div id="links-{slug}" class="sub" hidden>{sub}</div></div>')
        hidden = "" if slug == "report" else "hidden"
        articles.append(f'<article tabindex="-1" id="{slug}" {hidden}>{html}</article>')
    for item in THEMES:
        css = "".join(f'--{key}:{value};' for key,value in item["tokens"].items() if re.fullmatch("#[0-9a-fA-F]{6,8}", str(value)))
        palette.append(f'html[data-theme="{item["id"]}"]{{color-scheme:{item["scheme"]};{css}}}')
        options.append(f'<option value="{item["id"]}">{item["name"]}</option>')
    html = TEMPLATE.read_text()
    for key, value in [
        ("PALETTE", "".join(palette)), ("OPTIONS", "".join(options)),
        ("ICON", Path("packaging/io.github.amtoaer.Yingke.svg").read_text()),
        ("NAV", "".join(nav)), ("DOCUMENTS", "".join(articles)),
    ]:
        html = html.replace("{{"+key+"}}", value)
    assert "{{" not in html and 'src="https:' not in html
    (DOCS / "REPORT.html").write_text(html)
    print("PASS generated offline handbook", len(PAGES), "sections,", len(GALLERY), "screenshots")


if __name__ == "__main__":
    build()
