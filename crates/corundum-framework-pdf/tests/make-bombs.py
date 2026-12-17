#!/usr/bin/env python3
"""Build the two "bomb" fixtures for corundum-framework-pdf's decode-budget tests.

Both are hand-written PDFs, like the other fixtures in this directory. Neither is meant to
render: each declares an image far larger than any render could ask for, so the point of the
fixture is that the crate refuses it before hayro allocates.

  huge-image.pdf   one page, one DCTDecode image declaring 65535 x 65535 (about 4.3 G pixels,
                   roughly 12 GB of RGBA8). The JPEG stream itself is tiny; the size lives in
                   the image dictionary, which is where hayro reads it from.
  huge-flate.pdf   one page, one FlateDecode stream that expands to about 1 GB from 1 MiB of
                   input (a run of zeros), declared as an image of 32768 x 32768.

Run from the crate directory:  python3 tests/make-bombs.py
"""

import pathlib
import zlib

HERE = pathlib.Path(__file__).parent / "fixtures"


def build(objects: list[bytes], root: int = 1) -> bytes:
    """Assemble a PDF from numbered object bodies, with a correct xref."""
    out = bytearray(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n")
    offsets = {}
    for number, body in enumerate(objects, start=1):
        offsets[number] = len(out)
        out += b"%d 0 obj\n" % number
        out += body
        out += b"\nendobj\n"
    startxref = len(out)
    count = len(objects) + 1
    out += b"xref\n0 %d\n" % count
    out += b"0000000000 65535 f \n"
    for number in range(1, len(objects) + 1):
        out += b"%010d 00000 n \n" % offsets[number]
    out += b"trailer\n<< /Size %d /Root %d 0 R >>\n" % (count, root)
    out += b"startxref\n%d\n%%%%EOF\n" % startxref
    return bytes(out)


PAGE = (
    b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] "
    b"/Contents 4 0 R /Resources << /XObject << /Im0 5 0 R >> >> >>"
)
CONTENT = b"<< /Length %d >>\nstream\nq 595 0 0 842 0 0 cm /Im0 Do Q\n\nendstream"


def jpeg_stream(width: int, height: int) -> bytes:
    """A real, tiny grayscale JPEG, so the only thing huge about it is its dictionary."""
    # A 1x1 JPEG, hex-escaped into the fixture so the file stays readable and diffable.
    data = bytes.fromhex(
        "ffd8ffe000104a46494600010100000100010000ffdb004300ffffffffffffffffffffffff"
        "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff"
        "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff"
        "ffffffc00011080001000103011100021101031101ffc4001f0000010501010101010100"
        "0000000000000102030405060708090a0bffc400b51000020103030204030505040400"
        "00017d01020300041105122131410613516107227114328191a1082342b1c11552d1f0"
        "2433627282090a161718191a25262728292a3435363738393a434445464748494a5354"
        "55565758595a636465666768696a737475767778797a838485868788898a9293949596"
        "9798999aa2a3a4a5a6a7a8a9aab2b3b4b5b6b7b8b9c2c3c4c5c6c7c8c9cad2d3d4d5d6"
        "d7d8d9dae1e2e3e4e5e6e7e8e9eaf1f2f3f4f5f6f7f8f9faffda0008010100003f00fb"
        "fa28a2803fffd9"
    )
    return (
        b"<< /Type /XObject /Subtype /Image /Width %d /Height %d "
        b"/ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /DCTDecode /Length %d >>\n"
        b"stream\n" % (width, height, len(data))
    ) + data + b"\nendstream"


def flate_stream() -> bytes:
    """About 1 GiB of zeros from 1 MiB of deflate input."""
    raw = b"\x00" * (1024 * 1024)
    data = zlib.compress(raw, 9)
    return (
        b"<< /Type /XObject /Subtype /Image /Width 32768 /Height 32768 "
        b"/ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode /Length %d >>\n"
        b"stream\n" % len(data)
    ) + data + b"\nendstream"


def write(name: str, data: bytes) -> None:
    path = HERE / name
    path.write_bytes(data)
    print(f"{name}: {len(data)} bytes")


def main() -> None:
    here = HERE
    here.mkdir(parents=True, exist_ok=True)

    write(
        "huge-image.pdf",
        build(
            [
                b"<< /Type /Catalog /Pages 2 0 R >>",
                b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
                PAGE,
                CONTENT % 31,
                jpeg_stream(65535, 65535),
            ]
        ),
    )
    write(
        "huge-flate.pdf",
        build(
            [
                b"<< /Type /Catalog /Pages 2 0 R >>",
                b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
                PAGE,
                CONTENT % 31,
                flate_stream(),
            ]
        ),
    )


if __name__ == "__main__":
    main()