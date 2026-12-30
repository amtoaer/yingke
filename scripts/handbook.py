"""Produce the offline reading edition from the same Markdown, verified OpenAPI
examples and captured UI evidence. Rebuilding needs python-markdown-it-py.
The generated HTML itself has no remote dependencies.
"""
import base64
from html import escape
import json
from pathlib import Path
import re
from urllib.parse import urlencode

from markdown_it import MarkdownIt

DOCS = Path("docs")
TEMPLATE = Path("scripts/handbook.html")
EVIDENCE = DOCS / "evidence/0.2.0"
SPEC = json.loads((DOCS / "business.openapi.json").read_text())
THEMES = json.loads(Path("assets/themes.json").read_text())
M = MarkdownIt("commonmark", {"html": False}).enable("table")
PAGES = [
    ("report", "验收结果", "REPORT.md"),
    ("integration", "接入手册", "INTEGRATION.md"),
    ("api", "接口样例", "business.openapi.json"),
    ("sources", "来源核对", "SOURCES.md"),
    ("testing", "复现步骤", "TESTING.md"),
    ("readme", "使用说明", "../README.md"),
]
ROUTES = {file: "#" + slug for slug, _, file in PAGES}
ROUTES["README.md"] = "#readme"
ROUTES["REPORT.html"] = "#report"
ROUTES["REPORT.html#rust-example"] = "#rust-example"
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


def path_example(path, operation):
    params = {}
    for p in operation["parameters"]:
        if p["in"] == "path":
            path = path.replace("{" + p["name"] + "}", str(p["example"]))
        else:
            params[p["name"]] = p["example"]
    return path + (("?" + urlencode(params)) if params else "")


def examples():
    spec = SPEC["paths"]
    parts = [
        "<h1>接口样例</h1>",
        "<p>8 个只读接口，使用虚构剧目、人物和 ID。点击路径查看请求与响应。"
        "页面不发送网络请求。先验证剧目详情和单集资源，再接入目录与弹幕。</p>",
        '<p><a href="business.openapi.json">打开 OpenAPI 3.1 文件</a> · '
        '<a href="#integration">查看授权要求与错误表</a></p>',
        '<label class="filter">筛选接口<input id="filter" type="search" '
        'placeholder="输入路径、接口名或用途" autocomplete="off"></label>',
        '<p id="empty" role="status" hidden>未找到接口。请换一个关键词，或清空筛选条件。</p>',
    ]
    order = ["series", "play", "comments", "search", "catalog", "stars", "actor", "works"]
    for path, obj in sorted(spec.items(), key=lambda kv: order.index(kv[1]["get"]["operationId"])):
        operation = obj["get"]
        name = operation["operationId"]
        desc = operation["summary"]
        req = path_example(path, operation)
        example = operation["responses"]["200"]["content"]["application/json"]["example"]
        data = json.dumps(example, indent=2, ensure_ascii=False)
        parts.append(
            f'<details data-key="{escape(name+" "+path+" "+desc)}" {"open" if name=="series" else ""}>'
            f'<summary><code>GET {escape(path)}</code><span>{escape(desc)}</span></summary>'
            f'<div class="body"><h3>请求路径</h3><pre><code>{escape(req)}</code></pre>'
            f'<h3>示例响应</h3><pre><code>{escape(data)}</code></pre></div></details>'
        )
    return "".join(parts)


def render(slug, file):
    if slug == "api":
        return examples(), []
    text = (DOCS / file).read_text()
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
        if slug == "readme":
            url = url.removeprefix("docs/") if url.startswith("docs/") else "../" + url
        return f'href="{ROUTES.get(url, url)}"'
    html = re.sub(r'href="([^"]+)"', href, html)
    html = html.replace("<table>",'<div class="table" tabindex="0"><table>').replace("</table>","</table></div>")
    if slug == "integration":
        def source(title, path, identifier, symbols=()):
            code = Path(path).read_text()
            if symbols:
                matched = []
                for name in symbols:
                    pattern = r"^pub (?:trait|struct|enum) " + name + r"\b.*?^\}"
                    item = re.search(pattern, code, re.M | re.S)
                    if not item:
                        raise ValueError(f"Cannot find {name} in {path}")
                    matched.append(item[0])
                code = "\n\n".join(matched)
            return (
                f'<details id="{identifier}"><summary><code>{escape(title)}</code>'
                f'<span>查看源码</span></summary><div class="body">'
                f'<p><code>{escape(path)}</code></p><pre><code>{escape(code)}</code></pre></div></details>'
            )
        snippets = source("SampleCatalogue", "crates/hongguo/examples/in_process.rs", "rust-example")
        snippets += source("connect", "crates/desktop/src/sources.rs", "rust-connect")
        snippets += source("DramaSource · CommentPage", "crates/hongguo/src/service.rs", "rust-trait",
                           ("DramaSource", "CommentPage"))
        snippets += source("Query · Page", "crates/hongguo/src/lib.rs", "rust-query",
                           ("Query", "Page"))
        snippets += source("Show · Episode · Media", "crates/core/src/lib.rs", "rust-show",
                           ("Show", "Episode", "Media"))
        snippets += source("Stream", "crates/hongguo/src/play.rs", "rust-stream", ("Stream",))
        html, count = re.subn(
            r"<li>\[ \] (.*?)</li>",
            r'<li class="todo"><label><input type="checkbox"><span>\1</span></label></li>',
            html,
        )
        assert count == 7
        html = html.replace(
            '<ul>\n<li class="todo">',
            '<p class="note">勾选只保留到刷新页面。可复制下方记录，在本机补充实测结果。</p>'
            '<ul class="checklist">\n<li class="todo">',
        )
        start = html.index('<ul class="checklist">')
        after = html.index("</ul>", start) + len("</ul>")
        html = (html[:after] + '<h3>本轮验收记录</h3><pre id="record"><code></code></pre>'
                + html[after:])
        error_heading = "<h3>按错误码核对</h3>"
        assert error_heading in html
        html = html.replace(
            error_heading, error_heading +
            '<label class="filter">查找故障<input type="search" id="fault" '
            'placeholder="输入错误码、HTTP 状态码或现象" autocomplete="off"></label>'
            '<p id="fault-none" role="status" hidden>没有匹配项。请清空搜索词查看完整对照表。</p>',
        )
        marker = "<h3>代码导航</h3>"
        assert marker in html
        html = html.replace(marker, marker + snippets)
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
