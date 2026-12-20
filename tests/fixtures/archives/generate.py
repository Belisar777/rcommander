#!/usr/bin/env python3
"""Generate deterministic archive fixtures for rcommander stage 5 tests."""
import gzip
import io
import lzma
import os
import struct
import subprocess
import sys
import tarfile
import tempfile
import time
import zipfile
import zlib

OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.dirname(os.path.abspath(__file__))
os.makedirs(OUT, exist_ok=True)
MTIME = 1767225600  # 2026-01-01 00:00:00 UTC
ZIP_DATE = (2026, 1, 1, 0, 0, 0)

ENTRIES = [
    ("top.txt", b"hello\n", 0o100644, None),
    ("sub/b.txt", b"world!\n", 0o100644, None),
    ("empty", b"", 0o040755, None),
    ("link.txt", b"top.txt", 0o120777, "top.txt"),
]


def write_zip(path, entries):
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
        for name, data, mode, link in entries:
            info = zipfile.ZipInfo(name + ("/" if (mode & 0o170000) == 0o040000 else ""), date_time=ZIP_DATE)
            info.create_system = 3  # Unix
            info.external_attr = mode << 16
            if (mode & 0o170000) == 0o040000:
                info.external_attr |= 0x10
                info.compress_type = zipfile.ZIP_STORED
            else:
                info.compress_type = zipfile.ZIP_DEFLATED
            zf.writestr(info, data)
    with open(path, "wb") as f:
        f.write(buf.getvalue())


def make_tar(entries):
    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode="w", format=tarfile.USTAR_FORMAT) as tf:
        for name, data, mode, link in entries:
            info = tarfile.TarInfo(name)
            info.mtime = MTIME
            info.uid = 0
            info.gid = 0
            info.uname = ""
            info.gname = ""
            info.mode = mode & 0o7777
            if link is not None:
                info.type = tarfile.SYMTYPE
                info.linkname = link
                info.size = 0
                tf.addfile(info)
            elif (mode & 0o170000) == 0o040000:
                info.type = tarfile.DIRTYPE
                info.size = 0
                tf.addfile(info)
            else:
                info.type = tarfile.REGTYPE
                info.size = len(data)
                tf.addfile(info, io.BytesIO(data))
    return buf.getvalue()


def write_tar_family(prefix, entries):
    data = make_tar(entries)
    with open(prefix + ".tar", "wb") as f:
        f.write(data)
    gz_buf = io.BytesIO()
    with gzip.GzipFile(fileobj=gz_buf, mode="wb", mtime=0, filename="") as gz:
        gz.write(data)
    with open(prefix + ".tar.gz", "wb") as f:
        f.write(gz_buf.getvalue())
    with open(prefix + ".tar.xz", "wb") as f:
        f.write(lzma.compress(data, format=lzma.FORMAT_XZ))


def build_tree(root, entries):
    for name, data, mode, link in entries:
        path = os.path.join(root, name)
        if link is not None:
            os.makedirs(os.path.dirname(path), exist_ok=True)
            if os.path.lexists(path):
                os.remove(path)
            os.symlink(link, path)
        elif (mode & 0o170000) == 0o040000:
            os.makedirs(path, exist_ok=True)
        else:
            os.makedirs(os.path.dirname(path), exist_ok=True)
            with open(path, "wb") as f:
                f.write(data)
            os.chmod(path, mode & 0o7777)
        if link is None and (mode & 0o170000) != 0o040000:
            os.utime(path, (MTIME, MTIME))
        elif link is not None:
            os.utime(path, (MTIME, MTIME), follow_symlinks=False)
        elif (mode & 0o170000) == 0o040000:
            os.utime(path, (MTIME, MTIME))


def run(cmd, cwd=None):
    subprocess.run(cmd, cwd=cwd, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def make_7z_fixture(out_path, entries):
    with tempfile.TemporaryDirectory() as tmp:
        tree = os.path.join(tmp, "tree")
        os.makedirs(tree)
        names = []
        for name, _, _, _ in entries:
            names.append(name)
        if os.path.exists(out_path):
            os.remove(out_path)
        if not entries:
            run(["7z", "a", "-t7z", "-mx=0", "-mtc=off", "-mta=off", out_path], cwd=tree)
        elif names == ["../../escape"]:
            # Build a traversal entry explicitly with -spf.
            work = os.path.join(tmp, "a", "b")
            os.makedirs(work)
            with open(os.path.join(tmp, "escape"), "wb") as f:
                f.write(b"escape\n")
            os.utime(os.path.join(tmp, "escape"), (MTIME, MTIME))
            run(
                ["7z", "a", "-t7z", "-spf", "-mx=0", "-mtc=off", "-mta=off", out_path, "../../escape"],
                cwd=work,
            )
        else:
            build_tree(tree, entries)
            run(
                ["7z", "a", "-t7z", "-snl", "-mx=0", "-mtc=off", "-mta=off", out_path] + names,
                cwd=tree,
            )


def hdr_crc(body: bytes) -> bytes:
    return struct.pack("<H", zlib.crc32(body) & 0xFFFF)


def rar_main_header():
    body = struct.pack("<BHH", 0x73, 0x0000, 13) + b"\x00" * 6
    return hdr_crc(body) + body


def rar_file_header(name: bytes, data: bytes, attr: int):
    crc = zlib.crc32(data) & 0xFFFFFFFF
    dosdate = ((2026 - 1980) << 9) | (1 << 5) | 1
    flags = 0x8000
    body = struct.pack("<BHH", 0x74, flags, 0)
    body += struct.pack("<I", len(data))
    body += struct.pack("<I", len(data))
    body += struct.pack("<B", 3)  # HOST_OS Unix
    body += struct.pack("<I", crc)
    body += struct.pack("<I", dosdate << 16)
    body += struct.pack("<B", 20)
    body += struct.pack("<B", 0x30)  # store
    body += struct.pack("<H", len(name))
    body += struct.pack("<I", attr)
    body += name
    head_size = len(body) + 2
    body = struct.pack("<BHH", 0x74, flags, head_size) + body[5:]
    return hdr_crc(body) + body + data


def write_rar(path, entries):
    marker = bytes([0x52, 0x61, 0x72, 0x21, 0x1A, 0x07, 0x00])
    out = marker + rar_main_header()
    for name, data, mode, _ in entries:
        out += rar_file_header(name.encode(), data, mode)
    with open(path, "wb") as f:
        f.write(out)


sample_entries = ENTRIES
traversal_entries = [("../../escape", b"escape\n", 0o100644, None)]
absolute_entries = [("/etc/passwd", b"x\n", 0o100644, None)]
symlink_escape_entries = [("link", b"../../escape", 0o120777, "../../escape")]
empty_entries = []

for name, entries in [
    ("sample", sample_entries),
    ("traversal", traversal_entries),
    ("absolute", absolute_entries),
    ("symlink-escape", symlink_escape_entries),
    ("empty", empty_entries),
]:
    write_zip(os.path.join(OUT, name + ".zip"), entries)
    write_tar_family(os.path.join(OUT, name), entries)
    write_rar(os.path.join(OUT, name + ".rar"), entries)
    if name != "absolute":
        make_7z_fixture(os.path.join(OUT, name + ".7z"), entries)

print("done")
