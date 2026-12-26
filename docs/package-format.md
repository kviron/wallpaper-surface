# Read-only scene package index

The optional Rust `package` module supports a conservative subset of the
uncompressed PKGV archive container. This is independent code based on the
binary layout facts in [Frame-rust's public format notes](https://github.com/aliumutidiz/frame-rust/blob/26da6f605968506027e401d8dc31ab7df33132cf/docs/formats/pkg.md).
No upstream implementation, shaders, media or stock assets were included.
The layout was tested with original synthetic fixtures and a single explicit user-authorized real Workshop package index (PKGV0008) in a read-only metadata probe. No asset payload was read by that index probe. These notes are community observations, not an official
Wallpaper Engine container specification.

## Understood format

All numeric fields are unsigned 32-bit little-endian integers. The archive
starts with an integer giving the tag length, exactly eight ASCII tag bytes,
and an integer entry count. Each entry has a length-prefixed UTF-8 virtual
filename, an offset and a payload length. After the last table entry starts
the payload region; offsets are relative to the beginning of that region.

Explicit supported tags: PKGV0001, PKGV0002 (documented), PKGV0007 and PKGV0020
(documented observations), PKGV0008 (additional exact observed local package index). Other numeric versions, including PKGV0012, return
UnsupportedVersion; we cannot assume all revisions use the same layout. Tags,
compression/encryption, mobile containers, 64-bit table formats and extra
header fields outside this proven subset are not implemented. A malformed table
or an impossible byte range fails as a whole, not as a partially usable index.

## Headless API and trust boundary

* `PackageIndex::read(reader, archive_len, budget)` receives a caller-authorized
  reader positioned at byte zero, the actual immutable source length and
  explicit entry-count/per-entry path-length/total-metadata-byte grants. A valid table reads only its metadata; a malformed length/count can present bytes as purported metadata, also bounded by the supplied grant. Reads stop at
  the end of the table. The SDK creates no path, file, directory or network
  request; it stores only names and byte ranges, not asset payloads. Numeric
  overflow, truncated headers, bad names and spans are checked before returning.
  The consumer binds the index to the same immutable archive; declaring a size
  larger than the actual payload is a host contract violation detectable at
  the host read boundary. The reader itself need not expose a full payload.
* `Package::open(&bytes, budget)` is the fully backed in-memory alternative.
  `asset(name)` returns a borrowed exact original payload slice. No copying,
  decoding, decompressing or executing is involved. Unknown name returns None.
* Only nonempty canonical slash-separated relative UTF-8 paths are supported.
  Backslashes, colon/absolute names, empty path segments, dot/dot-dot segments,
  trailing dots/spaces and control characters are rejected. ASCII case aliases
  are rejected as duplicate names; lookups remain exact. Unicode normalization
  or OS filename aliasing is not attempted; Windows device aliases and names that are prefixes of other names are not filesystem-safe. These names are virtual IDs and
  **must never become OS paths**. The module offers no extraction interface.
* Nonempty spans may not overlap; empty entries, gaps and trailing bytes are
  allowed provided every span lies inside the backing source. This is a
  deliberately conservative subset; an archive with shared spans or alternate
  path separators may require a future explicitly reviewed compatibility mode.
* A resource budget is supplied by the host rather than a hidden universal size
  cap. Index allocations are proportional to the entry count and path bytes;
  no asset data is allocated. Decoders and parsers must impose their own grants.

## Synthetic proof

`cargo test --locked --offline --test package` validates all five supported
versions, relative offsets, exact borrowed slices, empty entries, unknown tags,
truncated reads, malformed paths, aliases, overlapping and out-of-range spans,
metadata-grant exhaustion, and I/O errors. A cursor containing only index bytes
describes a virtual payload of 4,294,967,295 bytes: the parser finishes exactly
at the payload start with no attempted payload read or allocation.

Next gate: parse a documented authored manifest subset from a returned
`scene.json` asset, interpret text/images and bindings into the [typed scene
subset](typed-scene.md), and validate exact synthetic pixel output. The current
module treats every payload as opaque data; it does not parse JSON, decode
textures, resolve assets outside the archive, or execute SceneScript. It does
not make Sombra or Minerva compatible with additional real Workshop scenes yet.

## Exact real PKGV0008 metadata witness

A previously user-selected local scene package (Cyberpunk Soldiers) was located
through the Sombra wallpaper catalog link, not a filesystem scan or external
retrieval. The [pinned public package notes](https://github.com/aliumutidiz/frame-rust/blob/f2ddd42d200d60a9e3ce2eda7160db099b7824b3/docs/formats/pkg.md#L12-L33)
describe the common length-prefixed relative-span structure and observed 0007/0020
versions, not an official all-version specification. The 0008 tag is admitted
explicitly because this actual file has the same validated index structure.
`examples/package-index.rs` uses the real SDK's `PackageIndex::read` over an
unbuffered read-only handle with explicit host grants; exact result V0008,
3,941,834 archive bytes, 18 entries, index=consumed 1,038 bytes, scene.json span
length 5,790. No asset payload read, no extraction, no author script/shader or
render execution. Other tags or malformed indices still reject. Run on a chosen
stable authorized file only:

```text
cargo run --locked --offline --example package-index -- <selected-package> 1024 8192 65536
```

The numbers are example host-selected entry, path-byte and index-byte grants,
not universal package limits. The separate optional scene-settings inspector may
read just the verified scene.json span to report typed settings; see
[scene-json](scene-json.md). The real package was not rendered.