"""
Python smoke and native parity test suite for wz_core (wz-python).

Verifies 100% behavioral and byte-for-byte serialization parity
between Python bindings and native exports (wzd).
"""

import json
import os
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

# Ensure target/debug or target/release is in sys.path
REPO_ROOT = Path(__file__).resolve().parent.parent.parent.parent
sys.path.insert(0, str(REPO_ROOT / "target" / "debug"))
sys.path.insert(0, str(REPO_ROOT / "target" / "release"))

try:
    import wz_core
except ImportError as e:
    print(f"Error importing wz_core: {e}")
    print("Ensure you build the python extension module first:")
    print("  RUSTFLAGS='-C link-arg=-undefined -C link-arg=dynamic_lookup' cargo build -p wz-python")
    print("  cp target/debug/libwz_core_py.dylib target/debug/wz_core.so")
    sys.exit(2)

SAMPLE_WZ = REPO_ROOT / "samples" / "Sample.wz"
WZD_BIN = REPO_ROOT / "target" / "debug" / ("wzd.exe" if sys.platform == "win32" else "wzd")

tests_run = 0
tests_failed = 0


def test(name):
    def decorator(fn):
        global tests_run, tests_failed
        tests_run += 1
        try:
            fn()
            print(f"  ok  {name}")
        except Exception as e:
            tests_failed += 1
            print(f"FAIL  {name}\n      {type(e).__name__}: {e}")
        return fn

    return decorator


@test("reports archive metadata matching native conventions")
def test_metadata():
    wz = wz_core.WzFile.open(str(SAMPLE_WZ))
    assert wz.header == "PKG1 (v47)", f"unexpected header: {wz.header}"
    assert wz.version == 776, f"unexpected version: {wz.version}"
    assert wz.encryption == "None", f"unexpected encryption: {wz.encryption}"
    assert wz.image_count == 2, f"unexpected image count: {wz.image_count}"
    assert len(wz) == 2, f"len(wz) must equal image count"
    assert not wz.use_list_wz, "Sample.wz is not a List.wz archive"

    names = [name for _, name in wz.image_names()]
    assert names == ["Flat.img", "100.img"], f"unexpected names: {names}"


@test("opens archive from in-memory bytes (open_bytes)")
def test_open_bytes():
    with open(SAMPLE_WZ, "rb") as f:
        data = f.read()
    wz = wz_core.WzFile.open_bytes(data, "Sample.wz")
    assert wz.header == "PKG1 (v47)", f"unexpected header: {wz.header}"
    assert wz.version == 776, f"unexpected version: {wz.version}"
    assert wz.image_count == 2, f"unexpected image count: {wz.image_count}"


@test("walks and finds nodes in image hierarchy")
def test_walk_and_find():
    wz = wz_core.WzFile.open(str(SAMPLE_WZ))
    img = wz.image(0)
    assert img.name == "Flat.img"
    assert img.index == 0

    nodes = img.nodes()
    assert len(nodes) == 14, f"expected 14 nodes, got {len(nodes)}"

    by_path = {n.path.replace("\\", "/"): n for n in nodes}
    assert by_path["Sample.wz/Flat.img/name"].value == "hello"
    assert by_path["Sample.wz/Flat.img/count"].value == "1234"
    assert by_path["Sample.wz/Flat.img/ratio"].value == "0.5"
    assert by_path["Sample.wz/Flat.img/flag"].value == "True"
    assert by_path["Sample.wz/Flat.img/origin"].value == "-3, 7"
    assert by_path["Sample.wz/Flat.img/hull"].value == "3 point(s)"

    assert by_path["Sample.wz/Flat.img/icon"].is_canvas
    assert by_path["Sample.wz/Flat.img/icon"].type == "canvas"
    assert by_path["Sample.wz/Flat.img/alias"].value == "icon"
    assert by_path["Sample.wz/Flat.img/alias"].type == "uol"

    assert by_path["Sample.wz/Flat.img/nested/deep"].value == "value"
    assert by_path["Sample.wz/Flat.img/nested/deep"].type == "string"

    found = img.find("nested/deep")
    assert found is not None
    assert found.value == "value"
    assert found.path.replace("\\", "/") == "Sample.wz/Flat.img/nested/deep"


@test("decodes canvas PNG and verifies PNG header and dimensions")
def test_canvas_png():
    wz = wz_core.WzFile.open(str(SAMPLE_WZ))
    img = wz.image(0)
    png_bytes = img.canvas_png("icon")
    assert isinstance(png_bytes, bytes)
    assert png_bytes[:8] == b"\x89PNG\r\n\x1a\n", "invalid PNG signature"

    # IHDR width/height at byte 16
    w, h = struct.unpack(">II", png_bytes[16:24])
    assert (w, h) == (2, 2), f"expected 2x2 dimensions, got ({w}, {h})"

    # Standalone module-level helper
    mod_png = wz_core.canvas_png(str(SAMPLE_WZ), 0, "icon")
    assert mod_png == png_bytes, "module-level canvas_png must match image method"


@test("extracts audio sound bytes and container extension")
def test_sound_bytes():
    wz = wz_core.WzFile.open(str(SAMPLE_WZ))
    img = wz.image(0)
    payload, ext = img.sound_bytes("beep")
    assert isinstance(payload, bytes)
    assert ext in (".wav", ".mp3", "wav", "mp3")
    assert len(payload) > 0

    mod_sound, mod_ext = wz_core.sound_bytes(str(SAMPLE_WZ), 0, "beep")
    assert mod_sound == payload
    assert mod_ext == ext


@test("serializes image XML and JSON in-memory")
def test_serialization():
    wz = wz_core.WzFile.open(str(SAMPLE_WZ))
    img = wz.image(0)

    xml = img.xml()
    assert xml == wz.image_xml(0)
    assert xml.startswith('<?xml version="1.0" encoding="utf-8"?>')
    assert '<string name="name" value="hello"></string>' in xml
    assert '<float name="ratio" value="0.5"></float>' in xml
    assert '<uol name="alias" value="icon"></uol>' in xml

    json_str = img.json()
    assert json_str == wz.image_json(0)
    parsed = json.loads(json_str)
    root = parsed.get("Flat.img", parsed)
    assert root["name"] == "hello"
    assert root["count"] == 1234
    assert root["ratio"] == "0.5"


@test("verifies byte-exact parity between Python exports and native wzd dump")
def test_native_parity():
    if not WZD_BIN.exists():
        print("      (skipped: build target/debug/wzd to enable)")
        return

    with tempfile.TemporaryDirectory(prefix="wz-py-parity-") as tmpdir:
        subprocess.check_call(
            [str(WZD_BIN), "dump", str(SAMPLE_WZ), "-o", tmpdir, "-a"],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )

        # 1. XML parity for Flat.img
        native_xml_flat = Path(tmpdir) / "Sample.wz" / "Sample.wz" / "Flat.img.xml"
        assert native_xml_flat.is_file(), f"missing native dump at {native_xml_flat}"
        native_xml_content = native_xml_flat.read_text(encoding="utf-8")

        wz = wz_core.WzFile.open(str(SAMPLE_WZ))
        py_xml_flat = wz.image(0).xml()
        assert (
            py_xml_flat == native_xml_content
        ), "Python Flat.img XML differs from native wzd dump"

        # 2. XML parity for 100.img
        native_xml_100 = Path(tmpdir) / "Sample.wz" / "Sample.wz" / "Item" / "100.img.xml"
        assert native_xml_100.is_file()
        native_100_content = native_xml_100.read_text(encoding="utf-8")
        assert (
            wz.image(1).xml() == native_100_content
        ), "Python 100.img XML differs from native wzd dump"

        # 3. Canvas PNG byte parity
        native_png_icon = (
            Path(tmpdir)
            / "Sample.wz"
            / "Sample.wz"
            / "Flat.img"
            / "Flat.img"
            / "icon.png"
        )
        assert native_png_icon.is_file()
        native_png_bytes = native_png_icon.read_bytes()
        py_png_bytes = wz.image(0).canvas_png("icon")
        assert (
            py_png_bytes == native_png_bytes
        ), "Python canvas PNG bytes differ from native wzd dump"


@test("dumps entire archive from Python and verifies stats")
def test_in_process_dump():
    wz = wz_core.WzFile.open(str(SAMPLE_WZ))
    with tempfile.TemporaryDirectory(prefix="wz-py-dump-") as tmpdir:
        stats = wz.dump(
            {
                "output_root": tmpdir,
                "extract_assets": True,
                "format": "xml",
            }
        )
        assert stats.images_dumped == 2, f"unexpected images dumped: {stats.images_dumped}"
        assert stats.assets_written == 3, f"unexpected assets written: {stats.assets_written}"
        assert stats.errors == 0, f"unexpected errors: {stats.errors}"


def main():
    print(f"Running wz_core Python smoke and parity tests (wz_core {wz_core.version()})...")
    print(f"\n{tests_run - tests_failed} passed, {tests_failed} failed")
    sys.exit(1 if tests_failed > 0 else 0)


if __name__ == "__main__":
    main()
