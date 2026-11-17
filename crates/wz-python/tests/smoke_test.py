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


_CHACHA20_KEY_OBSCURE = bytes([
    0x7B, 0x2F, 0x35, 0x48, 0x43, 0x95, 0x02, 0xB9,
    0xAE, 0x91, 0xA6, 0xE1, 0xD8, 0xD6, 0x24, 0xB4,
    0x33, 0x10, 0x1D, 0x3D, 0xC1, 0xBB, 0xC6, 0xF4,
    0xA5, 0xFE, 0xB3, 0x69, 0x6B, 0x56, 0xE4, 0x75,
])


def _rotl32(v: int, n: int) -> int:
    return ((v << n) | (v >> (32 - n))) & 0xFFFFFFFF


def _chacha20_block(key: bytes, nonce: bytes, counter: int) -> bytes:
    state = [
        0x61707865, 0x3320646E, 0x79622D32, 0x6B206574,
        *struct.unpack("<8I", key),
        counter & 0xFFFFFFFF,
        *struct.unpack("<3I", nonce),
    ]
    w = list(state)

    def qr(a: int, b: int, c: int, d: int) -> None:
        w[a] = (w[a] + w[b]) & 0xFFFFFFFF; w[d] = _rotl32(w[d] ^ w[a], 16)
        w[c] = (w[c] + w[d]) & 0xFFFFFFFF; w[b] = _rotl32(w[b] ^ w[c], 12)
        w[a] = (w[a] + w[b]) & 0xFFFFFFFF; w[d] = _rotl32(w[d] ^ w[a], 8)
        w[c] = (w[c] + w[d]) & 0xFFFFFFFF; w[b] = _rotl32(w[b] ^ w[c], 7)

    for _ in range(10):
        qr(0, 4, 8, 12); qr(1, 5, 9, 13); qr(2, 6, 10, 14); qr(3, 7, 11, 15)
        qr(0, 5, 10, 15); qr(1, 6, 11, 12); qr(2, 7, 8, 13); qr(3, 4, 9, 14)

    return struct.pack("<16I", *((w[i] + state[i]) & 0xFFFFFFFF for i in range(16)))


def _chacha20_xor(key: bytes, nonce: bytes, counter: int, data: bytes) -> bytes:
    out = bytearray(data)
    for idx in range(0, len(out), 64):
        block = _chacha20_block(key, nonce, (counter + idx // 64) & 0xFFFFFFFF)
        chunk = out[idx : idx + 64]
        for j in range(len(chunk)):
            out[idx + j] ^= block[j]
    return bytes(out)


def _build_ms_v4_fixture(file_name: str, salt: str, entry_name: str, payload: bytes) -> bytes:
    lower = file_name.lower()
    raw_rand = bytes(((i * 7 + 31) & 0xFF) for i in range(sum(ord(c) for c in lower) % 312 + 30))
    rand = bytes(((b - 256 if b >= 128 else b) >> 1) & 0xFF for b in raw_rand)
    encoded_version = 4 ^ rand[0]

    salt_units = [ord(c) for c in salt]
    hashed_salt_len = len(salt_units) ^ rand[0]
    salt_bytes = bytearray()
    for i, unit in enumerate(salt_units):
        a = next(x for x in range(256) if (((x | 0x4B) << 1) - x - 75) == unit)
        salt_bytes.append(rand[i] ^ a)
        salt_bytes.append(0)

    key = bytes(range(1, 17))
    flags = 3
    size = len(payload)
    size_aligned = ((size + 1023) // 1024) * 1024
    unk1, unk2 = 7, 9
    checksum = (flags + size + size_aligned + unk1 + sum(key)) & 0xFFFFFFFF

    name_units = entry_name.encode("utf-16-le")
    table_plain = bytearray()
    table_plain.extend(struct.pack("<i", len(entry_name)))
    table_plain.extend(name_units)
    for val in (checksum, flags, 0, size, size_aligned, unk1, unk2):
        table_plain.extend(struct.pack("<I", val & 0xFFFFFFFF))
    table_plain.extend(key)
    table_plain.extend(struct.pack("<ii", 0, 0))

    out = bytearray(raw_rand)
    out.append(encoded_version)
    out.extend(struct.pack("<i", hashed_salt_len))
    out.extend(salt_bytes)

    entry_count = 1
    pair_sum = sum(struct.unpack("<H", salt_bytes[i : i + 2])[0] for i in range(0, len(salt_bytes), 2))
    h = (hashed_salt_len + encoded_version + 4 + entry_count + pair_sum) & 0xFFFFFFFF

    name_salt = [ord(c) for c in f"{lower}{salt}"]
    header_key = bytes(
        ((name_salt[i % len(name_salt)] + i) & 0xFF) ^ _CHACHA20_KEY_OBSCURE[i]
        for i in range(32)
    )
    out.extend(_chacha20_xor(header_key, b"\x00" * 12, 0, struct.pack("<Ii", h, entry_count)))

    header_start = len(out) - 8
    entry_start = header_start + 8 + (sum(ord(c) * 3 for c in lower) % 212 + 64)
    out.extend(b"\x00" * (entry_start - len(out)))

    entry_key = bytes(
        ((i + (i % 3 + 2) * name_salt[len(name_salt) - 1 - (i % len(name_salt))]) & 0xFF)
        ^ _CHACHA20_KEY_OBSCURE[i]
        for i in range(32)
    )
    out.extend(_chacha20_xor(entry_key, b"\x00" * 12, 0, bytes(table_plain)))

    table_bytes = len(table_plain)
    read_ahead_end = entry_start + ((table_bytes + 63) // 64) * 64
    data_start = ((read_ahead_end + 1023) // 1024) * 1024
    out.extend(b"\x00" * (data_start - len(out)))

    key_hash = 0x811C9DC5
    for c in salt:
        key_hash = ((key_hash ^ ord(c)) * 0x01000193) & 0xFFFFFFFF
    digits = [b - ord("0") for b in str(key_hash).encode("ascii")]
    ename = [ord(c) for c in entry_name]
    img_key = bytes(
        ((i + ename[i % len(ename)] * (digits[i % len(digits)] % 2 + key[(digits[(i + 2) % len(digits)] + i) % len(key)] + (digits[(i + 1) % len(digits)] + i) % 5)) & 0xFF)
        ^ _CHACHA20_KEY_OBSCURE[i]
        for i in range(32)
    )
    nonce_data = bytearray(struct.pack("<III", key_hash, key_hash >> 1, (key_hash >> 1) ^ 0x6C))
    a, b, c, d = 0, 0, 90, 0
    for i in range(12):
        mask = (d + 11 * (i // 11) + (c ^ (i >> 2)) + (a ^ b)) & 0xFF
        nonce_data[i] ^= mask
        d -= 1; a += 8; b += 17; c += 43
    nonce = b"\x00\x00\x00\x00" + bytes(nonce_data[:8])
    counter = struct.unpack("<I", nonce_data[8:12])[0]

    enc_payload = bytearray(_chacha20_xor(img_key, nonce, counter, payload[:1024]))
    if len(payload) > 1024:
        enc_payload.extend(payload[1024:])
    out.extend(enc_payload)
    out.extend(b"\x00" * (size_aligned - len(enc_payload)))
    return bytes(out)


@test("opens and parses MS v4 (ChaCha20) bundle from bytes and file")
def test_ms_v4_chacha20():
    payload = b"#Property\nname = hello\ncount = 42\n"
    ms_bytes = _build_ms_v4_fixture("test_v4.ms", "salt", "Item/1.img", payload)

    wz_mem = wz_core.WzFile.open_bytes(ms_bytes, "test_v4.ms")
    assert wz_mem.image_count == 1
    img_mem = wz_mem.image(0)
    assert img_mem.name == "Item/1.img"
    assert img_mem.find("name").value == "hello"
    assert img_mem.find("count").value == "42"
    assert '<string name="name" value="hello"></string>' in img_mem.xml()
    parsed = json.loads(img_mem.json())
    assert parsed.get("1.img", parsed)["name"] == "hello"

    with tempfile.TemporaryDirectory(prefix="wz-py-msv4-") as tmpdir:
        ms_path = Path(tmpdir) / "test_v4.ms"
        ms_path.write_bytes(ms_bytes)
        wz_disk = wz_core.WzFile.open(str(ms_path))
        assert wz_disk.image_count == 1
        assert wz_disk.image(0).find("count").value == "42"


def main():
    print(f"Running wz_core Python smoke and parity tests (wz_core {wz_core.version()})...")
    print(f"\n{tests_run - tests_failed} passed, {tests_failed} failed")
    sys.exit(1 if tests_failed > 0 else 0)


if __name__ == "__main__":
    main()
