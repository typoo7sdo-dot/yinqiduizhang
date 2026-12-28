"""Render the Lite release notes, diagrams and source-linked manuals offline.

Run from the repository root with Python 3.10+. Only build-time tools use Python.
Inputs are trusted project Markdown files, not user-supplied financial records.
"""
from __future__ import annotations

import argparse
import base64
import json
import re
from html import escape
from pathlib import Path
from shutil import copyfile

DOCS = Path("docs")
DETAIL = "轻量版识别技术文档"
OVERVIEW = "轻量版技术文档"
GUIDE = "轻量版使用说明"
REPORT = "轻量版0.6.0识别回归报告"
DEMO = "六语种账单示例.xlsx"

CSS = """
*{box-sizing:border-box}html{scroll-padding-top:25px;color-scheme:light}
body{margin:0;color:#203941;background:#f2f5f6;font:16px/1.88 'Segoe UI','Microsoft YaHei UI',sans-serif}
header{background:#0b3538;color:#fafefd;border-bottom:5px solid #18aa88}
.hero,main{max-width:1460px;margin:0 auto;padding:0 4vw}
.hero{padding-top:34px;padding-bottom:33px}
.kicker{font-size:13px;letter-spacing:1.5px;font-weight:bold;color:#96e5cd}
h1{font-size:clamp(23px,3vw,38px);letter-spacing:-.6px;line-height:1.4;margin:9px 0}
header p{color:#cfebe7;font-size:15px;margin:8px 0}
header a{color:#c5f5e5;text-decoration:none;border-bottom:1px solid #5f938a}
main{display:grid;grid-template-columns:255px minmax(0,1fr);gap:36px;align-items:start;margin-top:28px;margin-bottom:65px}
nav{position:sticky;top:18px;max-height:95vh;overflow:auto;font-size:14px;padding-bottom:20px}
nav b{margin-left:12px;color:#547275;font-size:13px}nav a{display:block;color:#304e56;padding:10px 10px 10px 14px;line-height:1.55;border-left:3px solid #cddedc;text-decoration:none}
nav a:first-of-type{margin-top:10px}nav a.active,nav a:hover{background:#dceee8;color:#005547;border-color:#0f9075;font-weight:600}
nav .more{font-size:13px;font-weight:400;background:none;padding-left:14px;margin-top:12px}
article{min-width:0;border:1px solid #dce5e5;border-radius:13px;background:#fff;padding:24px clamp(19px,3vw,48px) 42px;overflow-wrap:anywhere}
article a{color:#006b64;text-underline-offset:3px}
p{margin:11px 0}strong,h3{color:#123c41}h2{font-size:24px;color:#005c50;line-height:1.52;padding-top:28px;margin:52px 0 18px;border-top:2px solid #bfdcd3}
h3{font-size:19px;line-height:1.5;padding-left:11px;border-left:3px solid #0b9b83;margin:30px 0 12px}
li{margin-bottom:10px}ul,ol{padding-left:25px}li::marker{color:#007762;font-weight:700}
figure{margin:23px 0}img{width:100%;display:block}figcaption{color:#607977;font-size:13px;text-align:center}
.scroll{overflow:auto;margin:17px 0;border-radius:9px;border:1px solid #d9e4e2}table{width:100%;font-size:14px;line-height:1.7;border-spacing:0;table-layout:auto}
th{text-align:left;color:#154a43;background:#e2f1ed}td,th{min-width:7em;vertical-align:top;border-bottom:1px solid #dde9e5;padding:12px}
td:first-child{font-weight:600}tr:nth-child(even){background:#f7f9fa}tr:last-child td{border-bottom:0}
code,button.ref,pre,dialog short{font-family:Consolas,'Microsoft YaHei UI',monospace;font-size:.92em}
code{color:#184e56;background:#edf3f5;padding:2px 4px;border-radius:5px;white-space:pre-wrap}
button{cursor:pointer;font:inherit}button.ref{border:1px solid #b9ded1;color:#005a49;background:#edf9f5;border-radius:5px;padding:1px 6px;max-width:100%;line-height:1.5;overflow-wrap:anywhere;text-align:left}
.ref:hover,.ref:focus-visible{background:#d2eee6;border-color:#018a6c}
pre{background:#112e34;color:#eef8f7;line-height:1.72;overflow:auto;padding:16px 19px;border-radius:9px;tab-size:4}
pre .lang{display:block;font:bold 11px 'Segoe UI';text-transform:uppercase;color:#8edcc4;letter-spacing:1.5px;margin-bottom:10px}
footer{border-top:1px solid #cedfda;margin:35px 0 0;padding-top:20px;color:#4a6b6b;font-size:14px}
dialog{padding:0;max-width:min(1050px,96vw);width:94vw;color:#f7fdfb;background:#102c32;border:0;border-radius:13px;box-shadow:0 10px 45px #09222740;overflow:hidden}
dialog::backdrop{background:rgba(4,19,26,.65)}dialog .bar{padding:14px 18px;display:flex;align-items:center;gap:10px;justify-content:space-between;background:#164349}
dialog .bar b{font:15px Consolas,monospace;overflow-wrap:anywhere}dialog button{flex:none;color:#fff;background:#245a5d;border:1px solid #87b6ac;border-radius:6px;padding:1px 11px;font-size:14px}
dialog pre{padding:12px 0 16px;margin:0;max-height:68vh;background:none;white-space:pre-wrap;overflow-wrap:anywhere}
dialog .row{display:grid;grid-template-columns:3.2em 1fr;padding:1px 12px;line-height:1.6}
dialog .n{color:#81b1b2;user-select:none;text-align:right;padding-right:15px}
dialog .on{background:#215b54;color:white;box-shadow:inset 3px 0 0 #65e0b4}dialog .on .n{color:#aceadb}
dialog small{display:block;color:#b1d0ce;padding:9px 18px;font-size:13px;border-top:1px solid #396065}
@media(max-width:970px){main{display:block;margin-top:18px}nav{position:static;max-height:none}article{padding:10px 16px 28px}h2{font-size:21px}h3{font-size:17px}td,th{padding:8px;min-width:6em}body{font-size:15px}main,.hero{padding-left:12px;padding-right:12px}nav a{padding:6px 11px}table{font-size:13px}pre{font-size:13px}}
@media print{body,header{color:#132c2e;background:#fff;font-size:10pt}main{display:block}.hero,main,article{margin:0;padding:0;border:none}.hero p,.kicker{color:#153b3b}nav,footer,dialog,header a,figcaption{display:none}h1{font-size:20pt}h2{font-size:15pt;margin-top:22px;padding-top:14px}h3{font-size:12pt}h2,h3{break-after:avoid}tr,img{break-inside:avoid}pre,.scroll{overflow:visible;white-space:pre-wrap;overflow-wrap:anywhere}pre{background:#f3f7f6;color:black}td,th{min-width:auto;padding:5px}table{font-size:9pt}.ref{border:0}button.ref:before{content:attr(data-dir)}}
"""
JS = """
const sheet=document.getElementById('source'), pane=document.getElementById('orig'), title=document.getElementById('loc');
document.addEventListener('click',e=>{
 const b=e.target.closest('button.ref');
 if(!b)return;
 const [path,ln,first,lines]=registry[b.dataset.key];
 title.textContent=path+'  ·  '+ln;
 pane.replaceChildren();
 lines.forEach((line,i)=>{
  let r=document.createElement('span'), n=document.createElement('span'), c=document.createElement('span');
  r.className='row'+(i+first===ln?' on':'');n.className='n';n.textContent=i+first;
  c.textContent=line||' ';r.append(n,c);pane.append(r)
 });
 sheet.showModal();pane.scrollTop=0;
 const hi=pane.querySelector('.on');
 if(hi)pane.scrollTop=Math.max(0,hi.getBoundingClientRect().top-pane.getBoundingClientRect().top-80);
});
document.getElementById('done').onclick=()=>sheet.close();
sheet.onclick=e=>{if(e.target===sheet)sheet.close()};
const headers=Array.from(document.querySelectorAll('h2')), items=Array.from(document.querySelectorAll('nav a.sec'));
function update(){let k=headers.filter(t=>t.getBoundingClientRect().top<105).length-1;items.forEach((it,i)=>it.classList.toggle('active',i===k))}
document.addEventListener('scroll',update,{passive:true});update();
"""


def read(file: Path) -> str:
    return file.read_text(encoding="utf-8")


def save(file: Path, content: str) -> None:
    file.write_text(content, encoding="utf-8", newline="\n")


def excerpt(name: str, line: int) -> list:
    """Prefer the whole enclosing Rust function, falling back to a bounded window."""
    lines = read(Path(name)).splitlines()
    if not 1 <= line <= len(lines) or not lines[line - 1].strip():
        raise ValueError(f"Stale source reference {name}:{line}")
    start, end = max(1, line - 3), min(len(lines), line + 24)
    if name.endswith(".rs"):
        pattern = re.compile(r"^(\s*)(?:pub(?:\([^)]+\))? )?(?:async )?(?:fn |struct |enum )")
        for top in range(line - 1, max(-1, line - 310), -1):
            match = pattern.match(lines[top])
            if not match:
                continue
            for j in range(top + 1, min(top + 325, len(lines))):
                if lines[j].rstrip() == match[1] + "}":
                    if j >= line - 1:
                        start, end = top + 1, j + 1
                    break
            break
    fragment = lines[start - 1:end]
    # The HTML sanitizer test deliberately contains a dummy local image URL.
    check = "\n".join(fragment).replace("file:///C:/unavailable", "")
    if re.search(r"(?:\b[a-zA-Z]:[\\/]|[A-Fa-f0-9]{48,})", check):
        raise ValueError(f"Inspect private paths or hashes at {name}:{line}")
    return [name, line, start, fragment]


class Manual:
    """Small renderer for the subset of Markdown used by these four manuals."""

    def __init__(self, targets: dict[str, str]):
        self.targets = targets
        self.references = {}
        self.registry = {}
        self.chapters = []
        self.subtitles = 0

    def code(self, text: str) -> str:
        match = re.fullmatch(r"([-\w/]+\.(?:rs|tsx?|mjs)):(\d+)", text)
        if not match:
            return f"<code>{escape(text)}</code>"
        if text not in self.references:
            key = f"r{len(self.registry)}"
            self.registry[key] = excerpt(match[1], int(match[2]))
            self.references[text] = key
        folder, short = text.rsplit("/", 1)
        return (f'<button class="ref" title="{escape(text)}" aria-label="查看 {escape(text)} 源码" '
                f'data-dir="{escape(folder)}/" data-key="{self.references[text]}">{escape(short)}</button>')

    def inline(self, line: str) -> str:
        tokens = re.compile(r"`[^`]+`|\*\*.+?\*\*|!?\[[^]]*\]\([^)]+\)")
        result, offset = [], 0
        for token in tokens.finditer(line):
            part = token[0]
            result.append(escape(line[offset:token.start()]))
            offset = token.end()
            if part.startswith("`"):
                result.append(self.code(part[1:-1]))
            elif part.startswith("**"):
                result.append("<strong>" + self.inline(part[2:-2]) + "</strong>")
            else:
                caption, url = re.fullmatch(r"!?\[([^]]*)\]\(([^)]+)\)", part).groups()
                link = escape(self.targets.get(url, url))
                if part.startswith("!"):
                    # Use a raster preview for the larger diagram, keep SVG for zoom.
                    asset = DOCS / url
                    if asset.with_suffix(".png").is_file():
                        asset = asset.with_suffix(".png")
                    mime = "image/png" if asset.suffix == ".png" else "image/svg+xml"
                    data = base64.b64encode(asset.read_bytes()).decode()
                    result.append(f'<figure><a href="{link}"><img src="data:{mime};base64,{data}" '
                                  f'alt="{escape(caption)}"></a><figcaption>点击图片打开矢量图，可放大查看</figcaption></figure>')
                else:
                    result.append(f'<a href="{link}">{escape(caption)}</a>')
        return "".join(result) + escape(line[offset:])

    def content(self, lines: list[str]) -> str:
        out = []
        state = ""
        first = False
        for s in lines + [""]:
            if state == "pre":
                if s.startswith("```"):
                    out.append("</pre>")
                    state = ""
                else:
                    out.append(escape(s) + "\n")
                continue
            group = ("table" if s.startswith("|") else "ol" if re.match(r"^\d+\. ", s)
                     else "ul" if s.startswith("- ") else "")
            if state != group:
                if state:
                    out.append("</table></div>" if state == "table" else f"</{state}>")
                state = group
                if group:
                    out.append('<div class="scroll"><table>' if group == "table" else f"<{group}>")
                    first = True
            if state == "table":
                if re.fullmatch(r"[\s:|-]+", s):
                    continue
                label = "th" if first else "td"
                first = False
                cells = re.split(r"(?<!\\)\|", s.strip("|"))
                row = "".join(f"<{label}>{self.inline(c.strip())}</{label}>" for c in cells)
                out.append(f"<tr>{row}</tr>")
            elif state:
                out.append("<li>" + self.inline(s.split(" ", 1)[1]) + "</li>")
            elif s.startswith("```"):
                state = "pre"
                out.append('<pre><span class="lang">' + escape(s[3:] or "text") + "</span>")
            elif s.startswith("## "):
                chapter = f"ch{len(self.chapters) + 1}"
                caption = self.inline(s[3:])
                self.chapters.append(f'<a class="sec" href="#{chapter}">{caption}</a>')
                out.append(f'<h2 id="{chapter}">{caption}</h2>')
            elif s.startswith("### "):
                self.subtitles += 1
                out.append(f'<h3 id="topic{self.subtitles}">{self.inline(s[4:])}</h3>')
            elif s.strip():
                out.append(f"<p>{self.inline(s)}</p>")
        if state:
            raise ValueError("Unclosed Markdown block")
        return "".join(out)

    def render(self, name: str, output: Path, links: dict[str, str]) -> None:
        title, *body = read(DOCS / (name + ".md")).splitlines()
        title = escape(title.removeprefix("# ").strip())
        article = self.content(body)
        files = len({x[0] for x in self.registry.values()})
        if files:
            label = f"{len(self.registry)} 个源码位置　/　{files} 个文件　/　3 组可复现实验"
            intro = "点击浅绿色的文件名和行号查看源码，按 Esc 返回。"
        else:
            label = "对账单助手轻量版 0.6.0　/　Windows x64　/　本地离线"
            intro = ""
        nav = "　".join(f'<a href="{escape(url)}">{escape(text)}</a>' for text, url in links.items())
        data = json.dumps(self.registry, ensure_ascii=False).replace("<", r"\u003c").replace(">", r"\u003e")
        save(output, f"""<!doctype html><html lang="zh-CN"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1"><title>{title}</title>
<style>{CSS}</style><body><header id="start"><div class="hero"><div class="kicker">{label}</div>
<h1>{title}</h1><p>{intro}　{nav}</p></div></header>
<main><nav><b>本页目录</b>{''.join(self.chapters)}<a class="more" href="#start">↑ 回到开头</a></nav>
<article>{article}<footer>对账单助手轻量版 0.6.0　·　离线阅读</footer></article></main>
<dialog id="source" aria-labelledby="loc"><div class="bar"><b id="loc"></b>
<button id="done" autofocus>关闭　Esc</button></div><pre id="orig"></pre>
<small>高亮行对应正文引用位置。代码对应交付时的工作树，修改后请按函数名重新定位。</small></dialog>
<script>const registry={data};
{JS}</script></body></html>""")
        print(name, len(self.chapters), "chapters,", len(self.registry), "locations")


def main() -> None:
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--dest", type=Path, default=Path(".build/lite-manuals"))
    root = cli.parse_args().dest.resolve()
    dst = root / "技术资料"
    dst.mkdir(parents=True, exist_ok=True)
    for file in ["轻量版识别架构图.svg", "轻量版识别架构图.png", "轻量版技术架构图.svg", "轻量版技术架构图.png",
                 *(doc + ".md" for doc in [GUIDE, DETAIL, OVERVIEW, REPORT])]:
        copyfile(DOCS / file, dst / file)
    copyfile(DOCS / (GUIDE + ".md"), root / "使用说明.md")
    save(dst / "AGENTS.md", read(Path("lite/AGENTS.md")).replace("](../docs/", "]("))
    # Only ship the four fictitious, reviewed HTML examples from the repository.
    for group in ["A_连续日结", "B_相差一分"]:
        folder = Path("轻量版识别示例") / group
        (dst / folder).mkdir(parents=True, exist_ok=True)
        for day in ["42.htm", "43.htm"]:
            copyfile(DOCS / folder / day, dst / folder / day)
    targets = {GUIDE + ".md": "../使用说明.html", DETAIL + ".md": DETAIL + ".html",
               REPORT + ".md": "../识别回归报告.html"}
    links = {"系统技术文档": OVERVIEW + ".html", "回归报告": "../识别回归报告.html", "亚洲版式与识别依据": "#ch12", "多语言引擎": "#ch10", "逐页进度与跳过": "#ch11"}
    if (dst / DEMO).is_file():
        links["六语种样例"] = DEMO
    Manual(targets).render(DETAIL, dst / (DETAIL + ".html"), links)
    Manual(targets).render(OVERVIEW, dst / (OVERVIEW + ".html"),
                           {"识别实现详解": DETAIL + ".html", "使用说明": "../使用说明.html"})
    Manual({}).render(GUIDE, root / "使用说明.html",
                      {"回归报告": "识别回归报告.html", "识别实现详解": "技术资料/" + DETAIL + ".html"})
    Manual({}).render(REPORT, root / "识别回归报告.html",
                      {"使用说明": "使用说明.html", "逐页进度与跳过": "技术资料/" + DETAIL + ".html#ch11"})


if __name__ == "__main__":
    main()
