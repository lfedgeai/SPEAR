"""Build the offline atlas supplement and source inventory / 生成离线架构地图补充数据与源码清单。"""
import argparse
import html
import json
import re
import subprocess
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "docs/diagrams"
SCOPES = ["src", "proto", "sdk/c/include", "sdk/rust/crates", "web-admin/src",
          "web-console/src", "packages/web-ui", "build.rs"]
SUFFIXES = {".rs", ".proto", ".h", ".ts", ".tsx", ".js", ".mjs", ".css"}


def catalog():
    # Preserve the curated base and its stable anchors. / 保留手工核对的基础图与固定锚点。
    base = (OUT / "spear-atlas-data.js").read_text()
    decoder = json.JSONDecoder()
    nodes = decoder.raw_decode(base.split("const atlasCatalog = ", 1)[1])[0]
    edges = decoder.raw_decode(base.split("const atlasLinks = ", 1)[1])[0]
    extra, districts, links = {}, [], []

    def district(region, key, zh, en):
        districts.append([region, key, zh, en, []])

    def node(key, name, path, zh, en):
        if key in nodes or key in extra or not (ROOT / path).is_file():
            raise ValueError((key, path))
        extra[key] = [name, path, zh, en]
        districts[-1][4].append(key)

    for line in (OUT / "atlas-domains.txt").read_text().splitlines():
        if not line or line.startswith("#"):
            continue
        parts = line.split("|")
        if parts[0] == "@":
            district(*parts[1:])
        elif parts[0] == ">":
            links.append(parts[1:])
        else:
            node(*parts)

    # Derive endpoints from server registrations, not proto directory names.
    # 接口归属取自实际服务注册，而非 proto 目录名。
    bindings = {}
    for owner, file in [("grpc", "src/sms/grpc_server.rs"), ("localgrpc", "src/spearlet/grpc_server.rs")]:
        for symbol in re.findall(r"\b(\w+Service)Server::new\s*\(", (ROOT / file).read_text()):
            bindings[symbol] = owner
    protos = [(s, p) for p in sorted((ROOT / "proto").rglob("*.proto"))
              for s in re.findall(r"^service\s+(\w+)", p.read_text(), re.M)]
    for i, (service, path) in enumerate(protos):
        if i % 6 == 0:
            district("infra", f"contracts{i}", f"RPC 契约 {i//6+1}", f"RPC contracts {i//6+1}")
        key = "rpc_" + service
        node(key, service, path.relative_to(ROOT).as_posix(), "gRPC 服务契约；不是服务实现。", "gRPC contract, not its implementation.")
        if service in bindings:
            links.append([bindings[service], key, "own", "注册协议端点", "Registers endpoint"])

    shell = (ROOT / "web-admin/src/app/AppShell.tsx").read_text()
    imports = dict(re.findall(r"import (\w+) from '@/([^']+)'", shell))
    by_path = {v[1]: k for k, v in nodes.items()}
    routes = defaultdict(list)
    for url, page in re.findall(r'<Route\s+path="([^"]+)"\s+element=\{<(\w+)', shell):
        routes[page].append(url)
    fresh = 0
    for page, urls in routes.items():
        path = "web-admin/src/" + imports[page] + ".tsx"
        key = by_path.get(path)
        if not key:
            if fresh % 5 == 0:
                district("web", f"routes{fresh}", f"管理台页面 {fresh//5+1}", f"Admin pages {fresh//5+1}")
            key = "page_" + page
            node(key, page, path, "管理台路由：" + ", ".join(urls), "Admin routes: " + ", ".join(urls))
            fresh += 1
        links.append(["admin", key, "call", "路由 " + ", ".join(urls), "Route " + ", ".join(urls)])
    all_nodes = {**nodes, **extra}
    for a, b, kind, *_ in edges + links:
        if a not in all_nodes or b not in all_nodes or kind not in {"own", "io", "rpc", "call"}:
            raise ValueError((a, b, kind))
    for d in districts:
        d[4] = " ".join(d[4])
    return all_nodes, [extra, districts, links], len(protos), sum(map(len, routes.values()))


def inventory(nodes, language, protocols, routes):
    zh = language == "zh"
    paths = defaultdict(list)
    for key, (name, path, *_) in nodes.items():
        if not (ROOT / path).is_file():
            raise ValueError(path)
        paths[path].append((key, name))
    files = subprocess.check_output(["git", "ls-files", "-co", "--exclude-standard", "-z", "--", *SCOPES], cwd=ROOT)
    files = sorted({p for p in files.decode().split("\0") if (ROOT / p).is_file() and
                    (Path(p).suffix in SUFFIXES or p in paths)} | paths.keys())
    groups = defaultdict(list)
    for p in files:
        parts = p.split("/")
        groups["/".join(parts[:3]) if len(parts) > 3 else "/".join(parts[:-1]) or "."].append(p)
    title = "架构地图 · 源码覆盖清单" if zh else "Architecture atlas · source inventory"
    note = ("图上组件有职责与关系说明；仅索引不表示无人调用或已退役。包含测试文件；不按 feature 或运行环境过滤。"
            if zh else "Mapped entries have component descriptions and relations. Index-only does not mean unused or retired. Includes test files, independent of features or runtime configuration.")
    summary = (f"{len(files)} 个文件 · {len(paths)} 个地图来源文件 · {protocols} 个 proto 服务 · {routes} 条 Admin 路由"
               if zh else f"{len(files)} files · {len(paths)} distinct mapped files · {protocols} proto services · {routes} Admin routes")
    markup = [f'<!doctype html><html lang="{language}"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>{title}</title>',
              '<style>body{max-width:1050px;margin:2em auto;padding:0 1em;font:15px/1.6 system-ui;color:#173d41}a{color:#086d60}summary{cursor:pointer}li{overflow-wrap:anywhere}input{padding:.6em;width:min(30em,90%)}small{color:#657475}</style>',
              f'<a href="spear-atlas-{language}.html">← {"返回地图" if zh else "Atlas"}</a><h1>{title}</h1><b>{summary}</b><p>{note}</p>',
              '<p><code>' + " · ".join(SCOPES) + "</code></p>",
              '<p>' + ('范围：上述目录的 Rust、proto、C 头文件、JS/TS、CSS 与已有地图入口。部署、示例、独立集成测试及构建产物不在清单内。'
                if zh else 'Scope: Rust, proto, C headers, JS/TS, CSS in these roots plus existing map anchors. Deployment, examples, separate integration tests and build artifacts are outside the inventory.') + '</p>',
              '<input type="search" aria-label="Filter" placeholder="'+('按路径或组件过滤' if zh else 'Filter by path or component')+'">']
    for group, rows in sorted(groups.items()):
        markup.append(f"<details><summary>{html.escape(group)} · {sum(p in paths for p in rows)}/{len(rows)}</summary><ul>")
        for p in rows:
            anchors = " · ".join(f'<a href="spear-atlas-{language}.html#{k}">{html.escape(n)}</a>' for k, n in paths.get(p, ()))
            markup.append(f'<li><a href="../../{html.escape(p,quote=True)}">{html.escape(p)}</a> · {anchors or ("仅索引" if zh else "Index only")}</li>')
        markup.append("</ul></details>")
    markup.append("""<script>// Filter inside collapsed groups / 同时过滤折叠分组中的文件。
document.querySelector('input').oninput=e=>{const q=e.target.value.toLowerCase().trim();for(const g of document.querySelectorAll('details')){let hits=0;for(const row of g.querySelectorAll('li')){row.hidden=!row.textContent.toLowerCase().includes(q);if(!row.hidden)hits++}g.hidden=!hits;g.open=!!q&&!!hits}}</script></html>""")
    return "\n".join(markup) + "\n"


def behavior_assets(nodes):
    # Resolve each curated symbol against its real definition on every build.
    # 每次生成都从真实函数定义解析位置；符号失效或不唯一时停止。
    flows, excerpts = {}, {}
    for row in (OUT / "atlas-behaviors.txt").read_text().splitlines():
        if not row or row.startswith("#"):
            continue
        owner, symbol, path, zh, en = row.split("|")
        if owner.startswith("@"):
            key = owner[1:]
            if key in flows:
                raise ValueError(key)
            flows[key] = []
            name, default, *_ = nodes[key]
            owner, path = name, default if path == "-" else path
        lines = (ROOT / path).read_text().splitlines()
        matches = [i for i, line in enumerate(lines) if re.search(r"\bfn " + re.escape(symbol) + r"\s*\(", line)]
        if len(matches) != 1:
            raise ValueError((path, symbol, matches))
        start = matches[0]
        ref = f"{key}-{len(flows[key])}"
        flows[key].append(dict(owner=owner, symbol=symbol, zh=zh, en=en, ref=ref, path=path, line=start+1))
        # Print the whole definition, through its matching indentation-level brace.
        # 显示整个定义，直至同缩进的结束大括号。
        indent = lines[start][:len(lines[start])-len(lines[start].lstrip())]
        end = next(i for i in range(start+1, len(lines)) if lines[i] == indent + "}")
        excerpts[ref] = "\n".join(f"{i+1:5}  {lines[i]}" for i in range(start,end+1))
    pages = {}
    for lang in ("zh", "en"):
        title = "行为入口 · 源码定位" if lang == "zh" else "Behavior entries · source locations"
        page = [f'<!doctype html><html lang="{lang}"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>{title}</title>',
                '<style>body{max-width:950px;margin:auto;padding:1rem;font:16px system-ui;color:#173d41}pre{overflow:auto;background:#f3f6f3;padding:1em}section:target{border-top:4px solid #16725e}a{color:#076653}</style>', f"<h1>{title}</h1>"]
        for key, steps in flows.items():
            for s in steps:
                page.append(f'<section id="{s["ref"]}"><h2>{html.escape(s[lang])}</h2>'
                            f'<a href="spear-atlas-{lang}.html#{key}">← {nodes[key][0]}</a> · '
                            f'<a href="../../{s["path"]}">{s["path"]}:{s["line"]}</a>'
                            f'<pre>{html.escape(excerpts[s["ref"]])}</pre></section>')
        pages[f"atlas-entries-{lang}.html"] = "\n".join(page) + "</html>\n"
    return flows, pages


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    nodes, data, protocols, routes = catalog()
    outputs = {"spear-atlas-extra.js": "// Generated map supplement / 自动生成地图补充数据\nconst [atlasExtra,atlasDistricts,atlasExtraLinks] = " +
               json.dumps(data, ensure_ascii=False, indent=1) + ";\n"}
    flows, pages = behavior_assets(nodes)
    outputs.update(pages)
    outputs["spear-atlas-extra.js"] += "const atlasBehaviors = " + json.dumps(flows, ensure_ascii=False, indent=1) + ";\n"
    for lang in ("zh", "en"):
        outputs[f"atlas-inventory-{lang}.html"] = inventory(nodes, lang, protocols, routes)
    for name, text in outputs.items():
        if args.check:
            if (OUT / name).read_text() != text:
                raise SystemExit(f"Stale atlas output: {name}")
        else:
            (OUT / name).write_text(text)
    print(f"{len(nodes)} nodes; {protocols} service declarations; {routes} admin routes.")


if __name__ == "__main__":
    main()
