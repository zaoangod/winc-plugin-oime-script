"""Build, install and verify Winc packages using the Python standard library."""

import argparse
import fcntl
import hashlib
import json
import os
import platform
import subprocess
import tempfile
import tomllib
import zipfile
from copy import deepcopy
from pathlib import Path

PLUGIN = Path("plugins/oime-script")
DIST = Path("dist")
PROGRAM = "oime-script"
BINARY = Path(os.environ.get("CARGO_TARGET_DIR", "target")) / "release" / PROGRAM
BUNDLE = "bin/" + PROGRAM
MARKET_COMMAND = "${plugin:dir}/.winc-bin/" + PROGRAM
TARGET_LIST = ("macos-arm64", "macos-x64", "linux-arm64", "linux-x64")
MANIFEST = json.loads((PLUGIN / "plugin.json").read_bytes())
VERSION = MANIFEST["version"]
PREFIX = f"{MANIFEST['id']}-{VERSION}"


def check_version():
    package = tomllib.loads(Path("Cargo.toml").read_text())["package"]
    lock = tomllib.loads(Path("Cargo.lock").read_text())
    if package["version"] != VERSION or not any(
        item["name"] == package["name"] and item["version"] == VERSION for item in lock["package"]
    ):
        raise ValueError("Cargo.toml, Cargo.lock and plugin.json must have the same version")


def host_target():
    system = {"Darwin": "macos", "Linux": "linux"}[platform.system()]
    arch = {"aarch64": "arm64", "arm64": "arm64", "x86_64": "x64"}[platform.machine()]
    return f"{system}-{arch}"


def process_commands(plugin):
    process = [item for item in plugin["permissions"] if item["kind"] == "process"]
    return process + plugin["contributes"]["commands"]


def check_market_plugin(plugin):
    if sorted(plugin["platforms"]) != ["linux", "macos"] or "requires" in plugin:
        raise ValueError("Expected a self-contained macOS and Linux plugin")
    if plugin["main"]["command"] != MARKET_COMMAND + " winc":
        raise ValueError("Unexpected formatter entry point")
    for item in process_commands(plugin):
        if item["command"] != MARKET_COMMAND:
            raise ValueError(f"Unexpected command: {item['command']}")


def manifest_bytes(plugin):
    return (json.dumps(plugin, ensure_ascii=False, indent=2) + "\n").encode()


def plugin_file_map(system=None):
    # 只打包清单引用的资源，避免将开发目录的临时文件收入 ZIP。
    plugin = deepcopy(MANIFEST)
    contribution = plugin["contributes"]
    name_list = ["LICENSE", "README.md", "locales/en-US.json", "locales/zh-CN.json"]
    name_list.extend(item["grammar"] for item in contribution["languages"])
    name_list.extend(item["path"] for item in contribution["snippets"])
    name_list.extend(item["icon"] for item in contribution["fileIcons"])
    name_list.extend(plugin["main"]["files"])
    content = {name: (PLUGIN / name).read_bytes() for name in name_list}
    content["CHANGELOG.md"] = Path("CHANGELOG.md").read_bytes()
    # 离线包和 PATH 通用包都不应触发市场程序下载。
    plugin["main"].pop("binaries", None)
    if system:
        plugin["platforms"] = [system]
        command = "${plugin:dir}/" + BUNDLE
    else:
        command = PROGRAM
        plugin["requires"] = [{"program": PROGRAM, "message": "%install%"}]
    for item in process_commands(plugin):
        item["command"] = command
    plugin["main"]["command"] = command + " winc"
    content["plugin.json"] = manifest_bytes(plugin)
    return content


def write_archive(path, content, executable=None):
    with zipfile.ZipFile(path, "w") as archive:
        for name, data in sorted(content.items()):
            entry = zipfile.ZipInfo(name)
            entry.external_attr = (0o100755 if name == executable else 0o100644) << 16
            archive.writestr(entry, data, compress_type=zipfile.ZIP_DEFLATED)


def unpack(path, folder, executable, plugin_id=None):
    with zipfile.ZipFile(path) as archive:
        if plugin_id and json.loads(archive.read("plugin.json"))["id"] != plugin_id:
            raise ValueError(f"Unexpected plugin in {path}")
        archive.extractall(folder)
    (folder / executable).chmod(0o755)


def verify_archive(path, content, executable=None):
    with zipfile.ZipFile(path) as archive:
        if sorted(archive.namelist()) != sorted(content):
            raise ValueError(f"Unexpected file list in {path}")
        for name, data in content.items():
            if archive.read(name) != data:
                raise ValueError(f"Content mismatch: {path}/{name}")
        if executable and not archive.getinfo(executable).external_attr >> 16 & 0o111:
            raise ValueError(f"Missing executable bit: {path}/{executable}")


def verify_formatter(program):
    # 在同一个进程中切换设置和修改文档，核对版本、选区边界和中文列号。
    def frame(method, params, request=None):
        msg = {"jsonrpc": "2.0", "method": "winc/" + method, "params": params}
        if request is not None:
            msg["id"] = request
        body = json.dumps(msg, ensure_ascii=False).encode()
        return f"Content-Length: {len(body)}\r\n\r\n".encode() + body

    doc = {"document": 1, "revision": 1}
    update = {**doc, "revision": 2}
    start = {"line": 1, "column": 4}
    end = {"line": 1, "column": 9}
    change = {"start": start, "end": end, "text": "[2,3]"}
    frames = [
        frame("initialize", {"settings": {"spaceAroundEquals": False}}),
        frame("documentOpened", {**doc, "text": "中文=[1,2];\r\n"}),
        frame("format", doc, 1),
        frame("settingsChanged", {"settings": {"spaceInsideArrays": True}}),
        frame("documentChanged", {**update, "baseRevision": 1, "changes": [change]}),
        frame("format", doc, 2),
        frame("format", {**update, "range": {"start": start, "end": end}}, 3),
        frame("format", update, 4),
        frame("documentClosed", update),
        frame("format", update, 5),
        frame("exit", {}),
    ]
    data = subprocess.check_output([program, "winc"], input=b"".join(frames), timeout=10)
    results = ["中文=[1, 2];\n", None, "[ 2, 3 ]", "中文 = [ 2, 3 ];\n", None]
    for request, expected in enumerate(results, 1):
        header, body = data.split(b"\r\n\r\n", 1)
        size = int(header.removeprefix(b"Content-Length: "))
        reply, data = json.loads(body[:size]), body[size:]
        if reply["id"] != request:
            raise ValueError(f"Unexpected response ID: {reply}")
        if expected is None:
            if "error" not in reply:
                raise ValueError(f"Expected out-of-sync error: {reply}")
        else:
            edits = reply["result"]["edits"]
            if len(edits) != 1 or edits[0]["text"] != expected:
                raise ValueError(f"Unexpected formatter result: {reply}")
            if request == 3 and (edits[0]["start"], edits[0]["end"]) != (start, end):
                raise ValueError(f"Formatter changed selection bounds: {reply}")
    if data:
        raise ValueError("Unexpected output after formatter replies")


def smoke_test(folder, executable):
    program = folder / executable
    verify_formatter(program)
    example = (folder if executable == BUNDLE else PLUGIN) / "examples/format.ime"
    subprocess.run([program, "check", example], check=True)
    if subprocess.check_output([program, "run", example]) != "通过\n".encode():
        raise ValueError(f"Unexpected output from {program}")
    script = folder / "错误 #1.ime"
    script.write_text("变量 = @;", encoding="utf-8")
    for command in MANIFEST["contributes"]["commands"]:
        env = {**os.environ, **command.get("env", {})}
        result = subprocess.run([program, command["args"][0], script], env=env, capture_output=True)
        if result.returncode != 1 or not result.stderr.startswith(f"{script}:1:10: ".encode()):
            raise ValueError(f"Unexpected diagnostic: {result.stderr!r}")


def build(kind, winc):
    executable = None
    if kind == "native":
        name = f"{PROGRAM}-{host_target()}.zip"
        executable = PROGRAM
        content = {PROGRAM: BINARY.read_bytes()}
    elif kind == "offline":
        target = host_target()
        name = f"{PREFIX}-{target}.zip"
        executable = BUNDLE
        content = plugin_file_map(target.split("-")[0])
        content[BUNDLE] = BINARY.read_bytes()
    else:
        name = f"{PREFIX}.zip"
        content = plugin_file_map()

    DIST.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="Winc 测试 ", dir=DIST) as tmp:
        root = Path(tmp)
        archive = root / name
        if winc:
            for file, data in content.items():
                path = root / "plugin" / file
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(data)
                if file == executable:
                    path.chmod(0o755)
            subprocess.run([winc, "plugin", "pack", root / "plugin", "-o", archive], check=True)
        else:
            write_archive(archive, content, executable)
        verify_archive(archive, content, executable)
        if executable:
            unpack(archive, root / "install", executable)
            smoke_test(root / "install", executable)
        archive.replace(DIST / name)
    print(DIST / name)
    return DIST / name


def plugins_dir():
    if folder := os.environ.get("WINC_PLUGINS_DIR"):
        return Path(folder).expanduser()
    if platform.system() == "Darwin":
        base = Path.home() / "Library" / "Application Support"
    else:
        base = Path(os.environ.get("XDG_CONFIG_HOME", ""))
        if not base.is_absolute():
            base = Path.home() / ".config"
    return base / "winc" / "plugins"


def install(archive, root):
    dest = root / "oime.script"
    root.mkdir(parents=True, exist_ok=True)
    # 与 Winc 共用目录锁，替换期间不让编辑器读到缺失或不完整的插件。
    with (root / ".winc-plugin-lock").open("ab") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        if dest.is_symlink() or (dest.exists() and not dest.is_dir()):
            raise ValueError(f"Refusing to replace {dest}")
        if dest.exists() and json.loads((dest / "plugin.json").read_bytes())["id"] != dest.name:
            raise ValueError(f"Different plugin at {dest}")

        with tempfile.TemporaryDirectory(prefix=".oime-script-", dir=root) as tmp:
            stage = Path(tmp) / "new"
            previous = Path(tmp) / "old"
            unpack(archive, stage, BUNDLE, dest.name)
            # 只移动目录，不复制旧版。替换失败时移回，成功后随临时目录清理。
            if dest.exists():
                dest.rename(previous)
            try:
                stage.rename(dest)
            except OSError:
                if previous.exists():
                    previous.rename(dest)
                raise
    return dest


def release_notes(section):
    # 只匹配完整的二级标题，避免混入未发布内容或其他版本。
    changelog = Path("CHANGELOG.md").read_text(encoding="utf-8")
    entries = [part.partition("\n") for part in changelog.split("\n## ")[1:]]
    matches = [body.strip() for title, _, body in entries if title.strip() == section]
    if len(matches) != 1 or not matches[0]:
        raise ValueError(f"Expected one non-empty '## {section}' section in CHANGELOG.md")
    return matches[0] + """

### 如何安装

1. 下载以 `oime.script-` 开头、带平台后缀的完整 ZIP。Apple Silicon Mac 选择 `macos-arm64`，Intel Mac 选择 `macos-x64`。Linux 按架构选择 `linux-arm64` 或 `linux-x64`。
2. 在 Winc 的「设置 → 插件 → 添加插件」中选择 ZIP，启用插件并核对权限。完整包已内置程序，无需另装 Rust 或 Python。

无平台后缀的通用插件使用 PATH 中的 `oime-script`。以 `oime-script-` 开头的 ZIP 只包含命令行程序，不能直接作为插件安装。

下载后可使用 `SHA256SUMS` 核对安装包的 SHA-256。
"""


def release(tag, repository):
    if tag != "v" + VERSION:
        raise ValueError(f"Expected tag v{VERSION}, got {tag}")
    if not repository:
        raise ValueError("Missing GitHub repository (OWNER/REPO)")
    notes = release_notes(tag)
    universal = DIST / f"{PREFIX}.zip"
    verify_archive(universal, plugin_file_map())
    asset_list = [universal]
    native_map = {target: DIST / f"{PROGRAM}-{target}.zip" for target in TARGET_LIST}
    for target, native in native_map.items():
        offline = DIST / f"{PREFIX}-{target}.zip"
        size = native.stat().st_size
        if not 0 < size <= 256 * 1024 * 1024:
            raise ValueError(f"Invalid archive size: {native}")
        with zipfile.ZipFile(native) as archive:
            program = archive.read(PROGRAM)
        if not program:
            raise ValueError(f"Empty program: {native}")
        verify_archive(native, {PROGRAM: program}, PROGRAM)
        verify_archive(offline, {**plugin_file_map(target.split("-")[0]), BUNDLE: program}, BUNDLE)
        asset_list.extend([native, offline])
    if set(DIST.glob("*.zip")) != set(asset_list):
        raise ValueError("Unexpected ZIP in dist/")
    digest = {path: hashlib.sha256(path.read_bytes()).hexdigest() for path in sorted(asset_list)}
    checksum = "".join(f"{value}  {path.name}\n" for path, value in digest.items())
    (DIST / "SHA256SUMS").write_text(checksum, encoding="utf-8")
    (DIST / "RELEASE_NOTES.md").write_text(notes, encoding="utf-8")
    plugin = deepcopy(MANIFEST)
    plugin["main"]["binaries"] = {
        target: {
            "url": f"https://github.com/{repository}/releases/download/{tag}/{path.name}",
            "sha256": digest[path],
            "size": path.stat().st_size,
        }
        for target, path in native_map.items()
    }
    (DIST / "registry").mkdir(exist_ok=True)
    (DIST / "registry" / "plugin.json").write_bytes(manifest_bytes(plugin))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "action", choices=["check", "universal", "native", "offline", "install", "notes", "release"]
    )
    parser.add_argument("--winc")
    parser.add_argument("--tag")
    parser.add_argument("--repository", default=os.environ.get("GITHUB_REPOSITORY"))
    option = parser.parse_args()
    check_version()
    check_market_plugin(MANIFEST)
    if option.action == "release":
        release(option.tag, option.repository)
    elif option.action == "notes":
        print(release_notes(option.tag or "未发布"), end="")
    elif option.action == "install":
        destination = install(build("offline", option.winc), plugins_dir())
        print(f"Installed {destination.name} {VERSION} at {destination}")
    elif option.action != "check":
        build(option.action, option.winc)
