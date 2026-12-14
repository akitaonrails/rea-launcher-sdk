//! Editing a PE image on disk: a new section, a new import.
//!
//! What lets a launcher load its own hook DLL without touching a running
//! game: the game's private copy gets the code it needs in a section of its
//! own, and the hook DLL in its import table, so Windows loads the DLL and
//! fills in its function addresses before the game starts. CMR1 used to
//! start the game suspended and inject the DLL with `VirtualAllocEx`,
//! `WriteProcessMemory` and `CreateRemoteThread`: the pattern antivirus
//! heuristics take for a trojan (a player's report on Quiver, 2026-11-04).
//!
//! Only the runtime copy is ever edited; the player's game folder stays
//! read-only (docs/STANDARDS.md). The edits keep every existing byte in
//! place: new headers go in the free space after the section table, new
//! data at the end of the file.

use super::{Error as PeError, Format, Pe, Section, format, u16_at, u32_at};

/// Initialised data, readable and writable: an import section.
pub const SCN_DATA_RW: u32 = 0x0000_0040 | 0x4000_0000 | 0x8000_0000;
/// Code and data, readable, writable and executable: a fix section that
/// holds both code and the table its import fills.
pub const SCN_CODE_RWX: u32 = 0x0000_0020 | 0x2000_0000 | 0x4000_0000 | 0x8000_0000;

/// `IMAGE_DLLCHARACTERISTICS_DYNAMIC_BASE`.
const DYNAMIC_BASE: u16 = 0x0040;
const SCN_WRITE: u32 = 0x8000_0000;
const DIR_IMPORT: usize = 1;
const DIR_BOUND_IMPORT: usize = 11;
const DIR_IAT: usize = 12;

/// Why an image could not be edited.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditError {
    /// The headers could not be read.
    Pe(PeError),
    /// No free space for one more section header before the first section.
    NoRoomForHeader,
    /// A section name longer than 8 bytes, or empty.
    BadSectionName(String),
    /// A DLL or function name that is empty or not ASCII.
    BadName(String),
    /// An import descriptor is bound (a bound import directory, or an
    /// address table holding addresses) and has no name table, so it can't
    /// be unbound to make room for the new import.
    BoundWithoutNames { dll_rva: u32 },
    /// The import table's address `rva` is not inside a writable section.
    IatOutsideWritableSection { rva: u32 },
    /// A field points outside the file.
    Outside { what: &'static str, rva: u32 },
}

impl std::fmt::Display for EditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EditError::Pe(e) => e.fmt(f),
            EditError::NoRoomForHeader => {
                f.write_str("no free space for another section header in the executable")
            }
            EditError::BadSectionName(name) => write!(f, "bad section name {name:?}"),
            EditError::BadName(name) => write!(f, "bad import name {name:?}"),
            EditError::BoundWithoutNames { dll_rva } => write!(
                f,
                "a bound import without a name table (name at rva {dll_rva:#x}) can't be unbound"
            ),
            EditError::IatOutsideWritableSection { rva } => {
                write!(
                    f,
                    "the import address table at rva {rva:#x} is not in a writable section"
                )
            }
            EditError::Outside { what, rva } => {
                write!(f, "{what} at rva {rva:#x} is outside the file")
            }
        }
    }
}

impl std::error::Error for EditError {}

impl From<PeError> for EditError {
    fn from(e: PeError) -> Self {
        EditError::Pe(e)
    }
}

/// One DLL in an image's import table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    pub dll: String,
    /// Functions imported by name, in table order (`#N` for an ordinal).
    pub functions: Vec<String>,
    /// Where the loader writes the function addresses (`FirstThunk`).
    pub iat_rva: u32,
}

/// Where the header fields live in this image.
struct Layout {
    format: Format,
    /// `NumberOfSections`.
    count_at: usize,
    optional: usize,
    /// The data directory array.
    dirs: usize,
    dir_count: usize,
    /// The section table.
    table: usize,
    sections: usize,
    section_align: u32,
    file_align: u32,
}

impl Layout {
    fn read(bytes: &[u8]) -> Result<Layout, EditError> {
        let (pe, format) = format(bytes)?;
        let optional = pe + 24;
        let optional_size = u16_at(bytes, pe + 20, "optional header size")? as usize;
        let (count_field, dirs) = match format {
            Format::Pe32 => (optional + 92, optional + 96),
            Format::Pe32Plus => (optional + 108, optional + 112),
        };
        // Synthetic images (tests) leave alignments at zero: use Windows'
        // defaults then.
        let nonzero = |v: u32, default: u32| if v == 0 { default } else { v };
        Ok(Layout {
            format,
            count_at: pe + 6,
            optional,
            dirs,
            dir_count: u32_at(bytes, count_field, "data directory count")? as usize,
            table: optional + optional_size,
            sections: u16_at(bytes, pe + 6, "section count")? as usize,
            section_align: nonzero(u32_at(bytes, optional + 32, "section alignment")?, 0x1000),
            file_align: nonzero(u32_at(bytes, optional + 36, "file alignment")?, 0x200),
        })
    }

    fn thunk(&self) -> usize {
        match self.format {
            Format::Pe32 => 4,
            Format::Pe32Plus => 8,
        }
    }

    fn dir(&self, bytes: &[u8], index: usize) -> Result<(u32, u32), EditError> {
        if index >= self.dir_count {
            return Ok((0, 0));
        }
        let at = self.dirs + index * 8;
        Ok((
            u32_at(bytes, at, "data directory")?,
            u32_at(bytes, at + 4, "data directory")?,
        ))
    }

    fn set_dir(&self, bytes: &mut [u8], index: usize, rva: u32, size: u32) {
        if index < self.dir_count {
            let at = self.dirs + index * 8;
            put_u32(bytes, at, rva);
            put_u32(bytes, at + 4, size);
        }
    }
}

fn put_u16(bytes: &mut [u8], at: usize, value: u16) {
    bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

fn put_u32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn align_up(value: u32, to: u32) -> u32 {
    value.div_ceil(to) * to
}

/// The file offset of `rva`, when a section's file bytes hold it.
fn offset_of(pe: &Pe, rva: u32, what: &'static str) -> Result<usize, EditError> {
    pe.va_to_offset(pe.image_base + u64::from(rva))
        .ok_or(EditError::Outside { what, rva })
}

/// The NUL-terminated ASCII string at `rva`.
fn string_at(bytes: &[u8], pe: &Pe, rva: u32, what: &'static str) -> Result<String, EditError> {
    let at = offset_of(pe, rva, what)?;
    let rest = &bytes[at..];
    let end = rest
        .iter()
        .position(|&b| b == 0)
        .ok_or(EditError::Outside { what, rva })?;
    Ok(String::from_utf8_lossy(&rest[..end]).into_owned())
}

/// The relative address the next section added to `bytes` gets.
pub fn next_section_rva(bytes: &[u8]) -> Result<u32, EditError> {
    let layout = Layout::read(bytes)?;
    let pe = Pe::parse(bytes)?;
    let end = pe
        .sections
        .iter()
        .map(|s| s.rva + s.virtual_size.max(s.raw_size))
        .max()
        .unwrap_or(layout.section_align);
    Ok(align_up(end, layout.section_align))
}

/// The section table's offset, with free (zero) room for one more header
/// before `first_raw`. When the bytes after the table are taken (Rally.exe
/// keeps a build stamp there, which the game may read from memory), the
/// table moves to the first free run in the header area, and
/// `SizeOfOptionalHeader` says where: no other byte moves. Errors when the
/// headers have no such run.
fn table_with_room(
    bytes: &mut [u8],
    layout: &Layout,
    first_raw: usize,
) -> Result<usize, EditError> {
    let count = layout.sections;
    let size = (count + 1) * 40;
    let zero = |bytes: &[u8], at: usize, len: usize| {
        bytes
            .get(at..at + len)
            .is_some_and(|run| run.iter().all(|&b| b == 0))
    };
    let next = layout.table + count * 40;
    if next + 40 <= first_raw && zero(bytes, next, 40) {
        return Ok(layout.table);
    }
    let start = (layout.table + count * 40).next_multiple_of(8);
    let found = (start..first_raw.saturating_sub(size) + 1)
        .step_by(8)
        .find(|&at| zero(bytes, at, size))
        .ok_or(EditError::NoRoomForHeader)?;
    let optional_size = found - layout.optional;
    let old = layout.table..layout.table + count * 40;
    let headers = bytes[old.clone()].to_vec();
    bytes[found..found + headers.len()].copy_from_slice(&headers);
    bytes[old].fill(0);
    let size_at = layout.optional - 4;
    put_u16(
        bytes,
        size_at,
        u16::try_from(optional_size).map_err(|_| EditError::NoRoomForHeader)?,
    );
    Ok(found)
}

/// Appends a section `name` holding `data` (its virtual size is
/// `data.len()`), placed at [`next_section_rva`]. Returns the new image and
/// the section. The new header goes in the zero bytes after the section
/// table; no existing byte moves.
pub fn add_section(
    bytes: &[u8],
    name: &str,
    data: &[u8],
    characteristics: u32,
) -> Result<(Vec<u8>, Section), EditError> {
    if name.is_empty() || name.len() > 8 || !name.is_ascii() {
        return Err(EditError::BadSectionName(name.into()));
    }
    if data.is_empty() {
        return Err(EditError::BadSectionName(format!("{name} (no data)")));
    }
    let layout = Layout::read(bytes)?;
    let pe = Pe::parse(bytes)?;
    // The headers end where the first section's file bytes start.
    let first_raw = pe
        .sections
        .iter()
        .filter(|s| s.raw_size > 0)
        .map(|s| s.raw_offset as usize)
        .min()
        .unwrap_or(bytes.len());
    let mut out = bytes.to_vec();
    let table = table_with_room(&mut out, &layout, first_raw)?;
    let header = table + layout.sections * 40;
    let rva = next_section_rva(bytes)?;
    let raw_offset = align_up(bytes.len() as u32, layout.file_align);
    let raw_size = align_up(data.len() as u32, layout.file_align);
    let section = Section {
        name: name.into(),
        rva,
        virtual_size: data.len() as u32,
        raw_offset,
        raw_size,
        characteristics,
    };
    let mut padded = [0u8; 8];
    padded[..name.len()].copy_from_slice(name.as_bytes());
    out[header..header + 8].copy_from_slice(&padded);
    put_u32(&mut out, header + 8, section.virtual_size);
    put_u32(&mut out, header + 12, rva);
    put_u32(&mut out, header + 16, raw_size);
    put_u32(&mut out, header + 20, raw_offset);
    put_u32(&mut out, header + 36, characteristics);
    put_u16(&mut out, layout.count_at, (layout.sections + 1) as u16);
    let size_of_image = align_up(rva + section.virtual_size, layout.section_align);
    put_u32(&mut out, layout.optional + 56, size_of_image);
    // The checksum is only checked for drivers; zero says "not computed".
    put_u32(&mut out, layout.optional + 64, 0);
    out.resize(raw_offset as usize, 0);
    out.extend_from_slice(data);
    out.resize((raw_offset + raw_size) as usize, 0);
    Ok((out, section))
}

/// The image's imports, read through the import directory.
pub fn imports(bytes: &[u8]) -> Result<Vec<Import>, EditError> {
    let layout = Layout::read(bytes)?;
    let pe = Pe::parse(bytes)?;
    let (rva, _) = layout.dir(bytes, DIR_IMPORT)?;
    if rva == 0 {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    let start = offset_of(&pe, rva, "import directory")?;
    for i in 0.. {
        let at = start + i * 20;
        let entry = bytes.get(at..at + 20).ok_or(EditError::Outside {
            what: "import descriptor",
            rva: rva + (i * 20) as u32,
        })?;
        if entry.iter().all(|&b| b == 0) {
            break;
        }
        let names = u32_at(bytes, at, "import names")?;
        let dll = string_at(
            bytes,
            &pe,
            u32_at(bytes, at + 12, "import dll")?,
            "dll name",
        )?;
        let iat_rva = u32_at(bytes, at + 16, "import addresses")?;
        let table = if names != 0 { names } else { iat_rva };
        let mut functions = Vec::new();
        let thunks = offset_of(&pe, table, "import name table")?;
        for k in 0.. {
            let (value, ordinal) = thunk_at(bytes, &layout, thunks + k * layout.thunk())?;
            if value == 0 {
                break;
            }
            functions.push(if ordinal {
                format!("#{}", value & 0xffff)
            } else {
                string_at(bytes, &pe, value as u32 + 2, "import name")?
            });
        }
        out.push(Import {
            dll,
            functions,
            iat_rva,
        });
    }
    Ok(out)
}

/// The import thunk at file offset `at`: its value, and whether it is an
/// ordinal.
fn thunk_at(bytes: &[u8], layout: &Layout, at: usize) -> Result<(u64, bool), EditError> {
    let lo = u32_at(bytes, at, "import thunk")?;
    Ok(match layout.format {
        Format::Pe32 => (u64::from(lo), lo & 0x8000_0000 != 0),
        Format::Pe32Plus => {
            let hi = u32_at(bytes, at + 4, "import thunk")?;
            (u64::from(lo) | (u64::from(hi) << 32), hi & 0x8000_0000 != 0)
        }
    })
}

/// Whether the address table at `iat_rva` holds what an unbound one does:
/// ordinals, or the RVAs of hint/name entries in the file. A bound table
/// holds function addresses instead.
fn holds_names(bytes: &[u8], pe: &Pe, layout: &Layout, iat_rva: u32) -> bool {
    let Ok(start) = offset_of(pe, iat_rva, "import addresses") else {
        return false;
    };
    for at in (start..).step_by(layout.thunk()) {
        let name = match thunk_at(bytes, layout, at) {
            Ok((0, _)) => return true,
            Ok((_, true)) => continue,
            Ok((value, false)) => u32::try_from(value).ok(),
            Err(_) => None,
        };
        let readable = name
            .is_some_and(|rva| string_at(bytes, pe, rva.wrapping_add(2), "import name").is_ok());
        if !readable {
            return false;
        }
    }
    false
}

/// Adds `dll` to the import table with `functions` by name, in a new data
/// section `section`. The loader writes the functions' addresses at
/// `iat_rva` (consecutive slots, in order) when given — inside a writable
/// section the caller laid out, such as a fix's table — else in the new
/// section. Bound imports are unbound (the loader then resolves every DLL
/// by name, as for any unbound image). A descriptor marked bound with no
/// name table is unbound too when the binding is stale (no bound import
/// directory, and its address table still holds names or ordinals, as in
/// SEGA Rally Revo's exes); otherwise it is refused
/// ([`EditError::BoundWithoutNames`]). Windows refuses to start the image
/// when `dll` or a function is missing, so the caller makes sure the DLL
/// sits next to the executable.
pub fn add_import(
    bytes: &[u8],
    section: &str,
    dll: &str,
    functions: &[&str],
    iat_rva: Option<u32>,
) -> Result<Vec<u8>, EditError> {
    for name in std::iter::once(&dll).chain(functions) {
        if name.is_empty() || !name.is_ascii() || name.contains('\0') {
            return Err(EditError::BadName((*name).into()));
        }
    }
    if functions.is_empty() {
        return Err(EditError::BadName(format!("{dll} (no functions)")));
    }
    let layout = Layout::read(bytes)?;
    let pe = Pe::parse(bytes)?;
    if let Some(rva) = iat_rva {
        let span = (functions.len() * layout.thunk()) as u32;
        let Some(sec) = pe.sections.iter().find(|s| {
            s.characteristics & SCN_WRITE != 0
                && rva >= s.rva
                && rva.saturating_add(span) <= s.rva.saturating_add(s.virtual_size.max(s.raw_size))
        }) else {
            return Err(EditError::IatOutsideWritableSection { rva });
        };
        if rva.saturating_add(span) > sec.rva.saturating_add(sec.raw_size)
            || (sec.raw_offset as usize).saturating_add((rva - sec.rva + span) as usize)
                > bytes.len()
        {
            return Err(EditError::Outside {
                what: "import address table",
                rva,
            });
        }
    }
    let mut image = bytes.to_vec();
    // The existing descriptors, unbound. When DataDirectory[12] (DIR_IAT) is
    // empty and existing FirstThunk tables live in a read-only section
    // (OutRun2006Tweaks' OR2006C2C.exe keeps both DIR_IMPORT and FirstThunks
    // in .rdata), moving DIR_IMPORT to the new section would otherwise stop
    // Windows 11's LdrpPrepareImportAddressTableForSnap from temporarily
    // unprotecting .rdata (rea-outrun-2006#7).
    let (old_rva, _) = layout.dir(bytes, DIR_IMPORT)?;
    let bound_dir = layout.dir(bytes, DIR_BOUND_IMPORT)?.0 != 0;
    // The loader takes the directory as absent when its address is 0,
    // whatever its size says (RtlImageDirectoryEntryToData).
    let missing_iat_dir = layout.dir(bytes, DIR_IAT)?.0 == 0;
    let mut readonly_iats: Vec<(usize, u32, u32)> = Vec::new();
    let mut descriptors: Vec<[u8; 20]> = Vec::new();
    if old_rva != 0 {
        let start = offset_of(&pe, old_rva, "import directory")?;
        for i in 0.. {
            let at = start + i * 20;
            let mut entry = [0u8; 20];
            entry.copy_from_slice(bytes.get(at..at + 20).ok_or(EditError::Outside {
                what: "import descriptor",
                rva: old_rva + (i * 20) as u32,
            })?);
            if entry.iter().all(|&b| b == 0) {
                break;
            }
            let field = |i: usize| u32::from_le_bytes(entry[i..i + 4].try_into().unwrap());
            let (names_rva, stamp, dll_rva, first_thunk) =
                (field(0), field(4), field(12), field(16));
            if stamp != 0 {
                // Without a name table the loader reads the names from the
                // address table, which is fine as long as it still holds
                // them: a stale binding, ignored when there is no bound
                // import directory.
                if names_rva == 0 && (bound_dir || !holds_names(bytes, &pe, &layout, first_thunk)) {
                    return Err(EditError::BoundWithoutNames { dll_rva });
                }
                entry[4..12].fill(0);
            }
            if missing_iat_dir {
                let sec_idx = pe.sections.iter().position(|s| {
                    first_thunk >= s.rva
                        && first_thunk < s.rva.saturating_add(s.virtual_size.max(s.raw_size))
                });
                if let Some(idx) = sec_idx
                    && pe.sections[idx].characteristics & SCN_WRITE == 0
                {
                    let table = if names_rva != 0 {
                        names_rva
                    } else {
                        first_thunk
                    };
                    let thunks_off = offset_of(&pe, table, "import name table")?;
                    let mut count = 0usize;
                    loop {
                        let (val, _) =
                            thunk_at(bytes, &layout, thunks_off + count * layout.thunk())?;
                        count += 1;
                        if val == 0 {
                            break;
                        }
                    }
                    let end_rva = first_thunk
                        .checked_add((count * layout.thunk()) as u32)
                        .ok_or(EditError::Outside {
                            what: "import address table",
                            rva: first_thunk,
                        })?;
                    readonly_iats.push((idx, first_thunk, end_rva));
                }
            }
            descriptors.push(entry);
        }
    }
    layout.set_dir(&mut image, DIR_BOUND_IMPORT, 0, 0);

    // The new section: descriptors (old, new, end), the name table, the
    // address table (unless the caller placed it), hint/name entries, the
    // DLL name.
    let base = next_section_rva(&image)?;
    let thunk = layout.thunk();
    let descriptors_size = (descriptors.len() + 2) * 20;
    let names_at = descriptors_size;
    let table_size = (functions.len() + 1) * thunk;
    let own_iat_at = names_at + table_size;
    let fixed = own_iat_at + if iat_rva.is_none() { table_size } else { 0 };
    let mut data = vec![0u8; fixed];
    let mut thunks = Vec::new();
    for name in functions {
        // Hint 0, the name, NUL, padded to an even address.
        thunks.push(base + data.len() as u32);
        data.extend_from_slice(&[0, 0]);
        data.extend_from_slice(name.as_bytes());
        data.push(0);
        if data.len() % 2 == 1 {
            data.push(0);
        }
    }
    let dll_at = data.len();
    data.extend_from_slice(dll.as_bytes());
    data.push(0);
    for (i, entry) in descriptors.iter().enumerate() {
        data[i * 20..i * 20 + 20].copy_from_slice(entry);
    }
    let first_thunk = iat_rva.unwrap_or(base + own_iat_at as u32);
    let new = descriptors.len() * 20;
    put_u32(&mut data, new, base + names_at as u32);
    put_u32(&mut data, new + 12, base + dll_at as u32);
    put_u32(&mut data, new + 16, first_thunk);
    for (k, value) in thunks.iter().enumerate() {
        let mut slots = vec![names_at + k * thunk];
        if iat_rva.is_none() {
            slots.push(own_iat_at + k * thunk);
        }
        for at in slots {
            put_u32(&mut data, at, *value);
        }
    }
    let (mut image, added) = add_section(&image, section, &data, SCN_DATA_RW)?;
    debug_assert_eq!(added.rva, base);
    // Windows ntdll!LdrpMapAndSnapDependency checks `*(ImageBase + FirstThunk) != 0`
    // before loading a descriptor's DLL (rea-colin-mcrae#7, #14), so a caller-placed
    // address table also starts with the unbound hint/name RVAs on disk.
    if let Some(rva) = iat_rva {
        let caller_iat = offset_of(&pe, rva, "import address table")?;
        for (k, &value) in thunks.iter().enumerate() {
            let at = caller_iat + k * thunk;
            image[at..at + thunk].fill(0);
            put_u32(&mut image, at, value);
        }
    }
    let out_layout = Layout::read(&image)?;
    out_layout.set_dir(&mut image, DIR_IMPORT, base, descriptors_size as u32);
    if !readonly_iats.is_empty() {
        let first_sec = readonly_iats[0].0;
        let same_section = readonly_iats.iter().all(|&(idx, _, _)| idx == first_sec);
        if same_section && out_layout.dir_count > DIR_IAT {
            let start = readonly_iats.iter().map(|&(_, s, _)| s).min().unwrap();
            let end = readonly_iats.iter().map(|&(_, _, e)| e).max().unwrap();
            out_layout.set_dir(&mut image, DIR_IAT, start, end - start);
        } else {
            for &(idx, _, _) in &readonly_iats {
                let flags_at = out_layout.table + idx * 40 + 36;
                let flags = u32_at(&image, flags_at, "section flags")?;
                put_u32(&mut image, flags_at, flags | SCN_WRITE);
            }
        }
    }
    Ok(image)
}

/// Clears `DYNAMIC_BASE`, so the image always loads at its preferred base:
/// code written for fixed addresses (a fix section) stays right. Old games
/// have no relocations and never set it; returns whether it was set.
pub fn fix_base(bytes: &mut [u8]) -> Result<bool, EditError> {
    let layout = Layout::read(bytes)?;
    let at = layout.optional + 70;
    let flags = u16_at(bytes, at, "dll characteristics")?;
    put_u16(bytes, at, flags & !DYNAMIC_BASE);
    Ok(flags & DYNAMIC_BASE != 0)
}

#[cfg(test)]
mod tests {
    use super::super::synthetic::{CODE, DATA, image};
    use super::*;

    /// `bytes` with 0x200 more bytes of header space (linkers leave room
    /// after the section table; the synthetic stub has almost none).
    fn roomy(bytes: Vec<u8>) -> Vec<u8> {
        let layout = Layout::read(&bytes).unwrap();
        let mut out = bytes[..0x200].to_vec();
        out.resize(0x400, 0);
        out.extend_from_slice(&bytes[0x200..]);
        for i in 0..layout.sections {
            let at = layout.table + i * 40 + 20;
            let raw = u32_at(&out, at, "raw").unwrap();
            put_u32(&mut out, at, raw + 0x200);
        }
        put_u32(&mut out, layout.optional + 60, 0x400);
        out
    }

    /// A PE32 image importing `KERNEL32.dll!ExitProcess` the usual way:
    /// descriptors in `.rdata`, the address table in `.data`.
    fn with_imports(format: Format) -> Vec<u8> {
        // .rdata at 0x2000: descriptor (0..40), name table (0x40), hint/name
        // (0x60), dll name (0x70).
        let mut rdata = vec![0u8; 0x80];
        put_u32(&mut rdata, 0, 0x2040);
        put_u32(&mut rdata, 12, 0x2070);
        put_u32(&mut rdata, 16, 0x3000);
        put_u32(&mut rdata, 0x40, 0x2060);
        rdata[0x62..0x62 + 11].copy_from_slice(b"ExitProcess");
        rdata[0x70..0x70 + 12].copy_from_slice(b"KERNEL32.dll");
        let mut data = vec![0u8; 0x40];
        put_u32(&mut data, 0, 0x2060);
        let mut bytes = image(
            format,
            0x40_0000,
            &[
                (".text", 0x1000, &[0xc3], CODE),
                (".rdata", 0x2000, &rdata, DATA),
                (".data", 0x3000, &data, DATA | 0x8000_0000),
            ],
        );
        let layout = Layout::read(&bytes).unwrap();
        layout.set_dir(&mut bytes, DIR_IMPORT, 0x2000, 40);
        roomy(bytes)
    }

    #[test]
    fn a_section_is_appended_without_moving_anything() {
        let before = with_imports(Format::Pe32);
        let (after, s) = add_section(&before, ".rea", &[0xcc; 0x30], SCN_CODE_RWX).unwrap();
        assert_eq!(&after[..0x80], &before[..0x80], "the stub is untouched");
        assert_eq!(
            after[0x400..before.len()],
            before[0x400..],
            "section data stays put"
        );
        let pe = Pe::parse(&after).unwrap();
        assert_eq!(pe.sections.len(), 4);
        assert_eq!((s.rva, s.virtual_size, s.raw_size), (0x4000, 0x30, 0x200));
        assert_eq!(s.raw_offset as usize, before.len(), "appended at the end");
        assert_eq!(pe.section(".rea"), Some(&s));
        assert_eq!(pe.va_to_offset(0x40_4000), Some(s.raw_offset as usize));
        assert_eq!(after[s.raw_offset as usize], 0xcc);
        let size_of_image =
            u32_at(&after, Layout::read(&after).unwrap().optional + 56, "x").unwrap();
        assert_eq!(size_of_image, 0x5000);
        assert_eq!(next_section_rva(&after).unwrap(), 0x5000);
    }

    #[test]
    fn bytes_after_the_table_stay_and_the_table_moves() {
        // Rally.exe keeps "Colin Mcrae Rally EXECUTABLE Compiled on ..."
        // right after its section table.
        let mut before = with_imports(Format::Pe32);
        let layout = Layout::read(&before).unwrap();
        let stamp_at = layout.table + layout.sections * 40;
        let stamp = b"Example EXECUTABLE Compiled on Jun  8 2000";
        before[stamp_at..stamp_at + stamp.len()].copy_from_slice(stamp);
        let (after, s) = add_section(&before, ".rea", &[0xcc; 0x10], SCN_CODE_RWX).unwrap();
        assert_eq!(
            &after[stamp_at..stamp_at + stamp.len()],
            stamp,
            "the stamp stays put"
        );
        let pe = Pe::parse(&after).unwrap();
        let names: Vec<_> = pe.sections.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, [".text", ".rdata", ".data", ".rea"]);
        assert_eq!(pe.section(".rea"), Some(&s));
        assert!(
            Layout::read(&after).unwrap().table > stamp_at,
            "the table moved past it"
        );
        // A second section (an import) fits too, and the old imports still read.
        let out = add_import(&after, ".reaimp", "hooks.dll", &["f"], None).unwrap();
        assert_eq!(imports(&out).unwrap().len(), 2);
        assert_eq!(&out[stamp_at..stamp_at + stamp.len()], stamp);
    }

    #[test]
    fn a_section_needs_free_header_space_and_a_good_name() {
        let bytes = with_imports(Format::Pe32);
        for name in ["", ".toolongname", "é"] {
            assert!(matches!(
                add_section(&bytes, name, &[1], DATA),
                Err(EditError::BadSectionName(_))
            ));
        }
        // No free run anywhere in the headers.
        let mut busy = bytes.clone();
        let layout = Layout::read(&busy).unwrap();
        for at in (layout.table + 3 * 40..0x400).step_by(16) {
            busy[at] = 1;
        }
        assert_eq!(
            add_section(&busy, ".rea", &[1], DATA).unwrap_err(),
            EditError::NoRoomForHeader
        );
    }

    #[test]
    fn an_import_is_added_after_the_existing_ones() {
        for format in [Format::Pe32, Format::Pe32Plus] {
            let bytes = with_imports(format);
            assert_eq!(
                imports(&bytes).unwrap(),
                [Import {
                    dll: "KERNEL32.dll".into(),
                    functions: vec!["ExitProcess".into()],
                    iat_rva: 0x3000
                }]
            );
            let out = add_import(&bytes, ".reaimp", "hooks.dll", &["one", "two_x"], None).unwrap();
            let found = imports(&out).unwrap();
            assert_eq!(found.len(), 2, "{format:?}");
            assert_eq!(found[0].dll, "KERNEL32.dll");
            assert_eq!(found[0].iat_rva, 0x3000, "the old address table stays");
            assert_eq!(found[1].dll, "hooks.dll");
            assert_eq!(found[1].functions, ["one", "two_x"]);
            let pe = Pe::parse(&out).unwrap();
            let s = pe.section(".reaimp").unwrap();
            assert!(found[1].iat_rva >= s.rva && found[1].iat_rva < s.rva + s.virtual_size);
        }
    }

    #[test]
    fn the_address_table_can_go_where_the_fix_reads_it() {
        let bytes = with_imports(Format::Pe32);
        let fix_rva = next_section_rva(&bytes).unwrap();
        let (bytes, fix) = add_section(&bytes, ".rea", &[0; 0x100], SCN_CODE_RWX).unwrap();
        let table = fix.rva + 0x40;
        let out = add_import(
            &bytes,
            ".reaimp",
            "cmrhooks.dll",
            &["a", "b", "c"],
            Some(table),
        )
        .unwrap();
        let found = imports(&out).unwrap();
        assert_eq!(found[1].iat_rva, fix_rva + 0x40);
        // Windows ntdll!LdrpMapAndSnapDependency skips any descriptor whose
        // FirstThunk[0] is 0 on disk (rea-colin-mcrae#7, #14): the unbound
        // slots must hold the non-zero hint/name RVAs until the loader
        // overwrites them with export addresses, without touching bytes past
        // the table.
        let pe = Pe::parse(&out).unwrap();
        let at = pe.va_to_offset(pe.image_base + u64::from(table)).unwrap();
        for k in 0..3 {
            let rva = u32_at(&out, at + k * 4, "iat slot").unwrap();
            assert_ne!(rva, 0, "slot {k} must be non-zero on disk for Windows");
        }
        assert_eq!(&out[at + 12..at + 16], &[0; 4]);
        // A table in a read-only section is refused.
        assert_eq!(
            add_import(&bytes, ".reaimp", "x.dll", &["a"], Some(0x2000)).unwrap_err(),
            EditError::IatOutsideWritableSection { rva: 0x2000 }
        );
    }

    /// OR2006C2C.exe's layout: the descriptors and both address tables
    /// (KERNEL32.dll!ExitProcess at 0x2080, USER32.dll!GetFocus at 0x2088)
    /// in read-only `.rdata`, no IAT directory; `more` sections after it.
    fn readonly_thunks(more: &[(&str, u32, &[u8], u32)]) -> Vec<u8> {
        let mut rdata = vec![0u8; 0xc0];
        // Descriptor 0: KERNEL32.dll!ExitProcess, FirstThunk at 0x2080..0x2088.
        put_u32(&mut rdata, 0, 0x2040);
        put_u32(&mut rdata, 12, 0x2070);
        put_u32(&mut rdata, 16, 0x2080);
        put_u32(&mut rdata, 0x40, 0x2060);
        put_u32(&mut rdata, 0x80, 0x2060);
        rdata[0x62..0x62 + 11].copy_from_slice(b"ExitProcess");
        rdata[0x70..0x70 + 12].copy_from_slice(b"KERNEL32.dll");
        // Descriptor 1: USER32.dll!GetFocus, FirstThunk at 0x2088..0x2090.
        put_u32(&mut rdata, 20, 0x2048);
        put_u32(&mut rdata, 32, 0x20a0);
        put_u32(&mut rdata, 36, 0x2088);
        put_u32(&mut rdata, 0x48, 0x2090);
        put_u32(&mut rdata, 0x88, 0x2090);
        rdata[0x92..0x92 + 8].copy_from_slice(b"GetFocus");
        rdata[0xa0..0xa0 + 10].copy_from_slice(b"USER32.dll");

        let mut sections: Vec<(&str, u32, &[u8], u32)> = vec![
            (".text", 0x1000, &[0xc3], CODE),
            (".rdata", 0x2000, &rdata, DATA),
        ];
        sections.extend_from_slice(more);
        let mut bytes = image(Format::Pe32, 0x40_0000, &sections);
        let layout = Layout::read(&bytes).unwrap();
        layout.set_dir(&mut bytes, DIR_IMPORT, 0x2000, 60);
        roomy(bytes)
    }

    #[test]
    fn readonly_existing_iat_declares_iat_directory_when_missing() {
        // OutRun2006Tweaks' OR2006C2C.exe keeps both its import descriptors
        // and its FirstThunk arrays inside read-only .rdata, with
        // DataDirectory[12] (DIR_IAT) left at (0, 0). Moving DIR_IMPORT to
        // the new section without declaring DIR_IAT made Windows 11
        // ntdll!LdrpPrepareImportAddressTableForSnap leave .rdata read-only
        // and fault with 0xC0000005 on the first snapped thunk
        // (rea-outrun-2006#7).
        let bytes = readonly_thunks(&[]);
        assert_eq!(
            Layout::read(&bytes).unwrap().dir(&bytes, 12).unwrap(),
            (0, 0)
        );

        let out = add_import(
            &bytes,
            ".readi",
            "rea_dinput.dll",
            &["rea_dinput_load"],
            None,
        )
        .unwrap();
        let out_layout = Layout::read(&out).unwrap();
        assert_eq!(
            out_layout.dir(&out, 12).unwrap(),
            (0x2080, 0x10),
            "DIR_IAT covers both .rdata FirstThunk tables including null terminators"
        );
        // Existing non-zero DIR_IAT is preserved untouched, and writable .data
        // FirstThunks leave DIR_IAT at (0, 0).
        let again = add_import(&out, ".reahook", "rea_close_hook.dll", &["attach"], None).unwrap();
        assert_eq!(
            Layout::read(&again).unwrap().dir(&again, 12).unwrap(),
            (0x2080, 0x10)
        );
        let writable = with_imports(Format::Pe32);
        let out_rw = add_import(&writable, ".reaimp", "hooks.dll", &["f"], None).unwrap();
        assert_eq!(
            Layout::read(&out_rw).unwrap().dir(&out_rw, 12).unwrap(),
            (0, 0)
        );
    }

    /// A section's characteristics, by name.
    fn flags(bytes: &[u8], name: &str) -> u32 {
        Pe::parse(bytes)
            .unwrap()
            .section(name)
            .unwrap()
            .characteristics
    }

    /// The loader reads the IAT directory as absent when its address is 0,
    /// whatever its size (RtlImageDirectoryEntryToData): the read-only
    /// tables are declared then too.
    #[test]
    fn an_iat_directory_without_an_address_counts_as_missing() {
        let mut bytes = readonly_thunks(&[]);
        let layout = Layout::read(&bytes).unwrap();
        layout.set_dir(&mut bytes, DIR_IAT, 0, 0x10);
        let out = add_import(&bytes, ".readi", "rea_dinput.dll", &["load"], None).unwrap();
        assert_eq!(
            Layout::read(&out).unwrap().dir(&out, DIR_IAT).unwrap(),
            (0x2080, 0x10)
        );
    }

    /// The usual linker output: an IAT directory already declared. Nothing
    /// about it changes, nor any section's protection.
    #[test]
    fn a_declared_iat_directory_and_the_sections_stay_as_they_were() {
        let mut bytes = readonly_thunks(&[]);
        let layout = Layout::read(&bytes).unwrap();
        layout.set_dir(&mut bytes, DIR_IAT, 0x2080, 0x40);
        let out = add_import(&bytes, ".readi", "rea_dinput.dll", &["load"], None).unwrap();
        assert_eq!(
            Layout::read(&out).unwrap().dir(&out, DIR_IAT).unwrap(),
            (0x2080, 0x40)
        );
        for name in [".text", ".rdata"] {
            assert_eq!(flags(&out, name), flags(&bytes, name), "{name}");
        }
    }

    /// Read-only address tables in two sections can't share one IAT
    /// directory range worth declaring: both sections become writable
    /// instead, and the directory stays empty.
    #[test]
    fn readonly_tables_in_two_sections_make_both_writable() {
        let mut idata = vec![0u8; 0x10];
        put_u32(&mut idata, 0, 0x2090);
        let mut bytes = readonly_thunks(&[(".idata", 0x3000, &idata, DATA)]);
        // USER32's FirstThunk moves to .idata.
        let pe = Pe::parse(&bytes).unwrap();
        let at = pe.va_to_offset(0x40_2000 + 36).unwrap();
        put_u32(&mut bytes, at, 0x3000);
        let out = add_import(&bytes, ".readi", "rea_dinput.dll", &["load"], None).unwrap();
        assert_eq!(
            Layout::read(&out).unwrap().dir(&out, DIR_IAT).unwrap(),
            (0, 0)
        );
        assert_eq!(flags(&out, ".rdata"), DATA | SCN_WRITE);
        assert_eq!(flags(&out, ".idata"), DATA | SCN_WRITE);
        assert_eq!(flags(&out, ".text"), CODE, "no address table there");
    }

    /// A caller-placed address table holds exactly the name table's
    /// entries on disk (what the PE format says an unbound IAT holds), in
    /// 8-byte slots on PE32+.
    #[test]
    fn a_caller_placed_table_starts_as_a_copy_of_the_name_table() {
        for format in [Format::Pe32, Format::Pe32Plus] {
            let bytes = with_imports(format);
            let (bytes, fix) = add_section(&bytes, ".rea", &[0xee; 0x100], SCN_CODE_RWX).unwrap();
            let table = fix.rva + 0x40;
            let out =
                add_import(&bytes, ".reaimp", "cmrhooks.dll", &["a", "bb"], Some(table)).unwrap();
            let layout = Layout::read(&out).unwrap();
            let pe = Pe::parse(&out).unwrap();
            let offset = |rva: u32| pe.va_to_offset(pe.image_base + u64::from(rva)).unwrap();
            let (dir, _) = layout.dir(&out, DIR_IMPORT).unwrap();
            let names = u32_at(&out, offset(dir) + 20, "names").unwrap();
            assert_eq!(u32_at(&out, offset(dir) + 36, "first").unwrap(), table);
            let thunk = layout.thunk();
            let (names, slots) = (offset(names), offset(table));
            for k in 0..2 {
                assert_eq!(
                    out[slots + k * thunk..slots + (k + 1) * thunk],
                    out[names + k * thunk..names + (k + 1) * thunk],
                    "{format:?} slot {k}"
                );
            }
            assert_eq!(
                out[slots + 2 * thunk],
                0xee,
                "{format:?}: the fix's bytes after the table stay"
            );
        }
    }

    #[test]
    fn bound_imports_are_unbound_and_unbindable_ones_refused() {
        let mut bytes = with_imports(Format::Pe32);
        let pe = Pe::parse(&bytes).unwrap();
        let desc = pe.va_to_offset(0x40_2000).unwrap();
        put_u32(&mut bytes, desc + 4, u32::MAX);
        let layout = Layout::read(&bytes).unwrap();
        layout.set_dir(&mut bytes, DIR_BOUND_IMPORT, 0x200, 0x20);
        let out = add_import(&bytes, ".reaimp", "hooks.dll", &["f"], None).unwrap();
        assert_eq!(layout.dir(&out, DIR_BOUND_IMPORT).unwrap(), (0, 0));
        let new_dir = layout.dir(&out, DIR_IMPORT).unwrap().0;
        let pe = Pe::parse(&out).unwrap();
        let at = pe.va_to_offset(pe.image_base + u64::from(new_dir)).unwrap();
        assert_eq!(u32_at(&out, at + 4, "stamp").unwrap(), 0);
        // Bound with no name table: the names are gone, so refuse.
        put_u32(&mut bytes, desc, 0);
        assert!(matches!(
            add_import(&bytes, ".reaimp", "hooks.dll", &["f"], None),
            Err(EditError::BoundWithoutNames { .. })
        ));
    }

    /// SEGA Rally Revo's exes: every descriptor stamped bound (`0xFFFFFFFF`,
    /// forwarder chain too), no bound import directory, some descriptors
    /// without a name table. With `iat` written into the address table.
    fn stale_binding(format: Format, iat: u32) -> Vec<u8> {
        let mut bytes = with_imports(format);
        let pe = Pe::parse(&bytes).unwrap();
        let desc = pe.va_to_offset(0x40_2000).unwrap();
        put_u32(&mut bytes, desc, 0);
        put_u32(&mut bytes, desc + 4, u32::MAX);
        put_u32(&mut bytes, desc + 8, u32::MAX);
        let slot = pe.va_to_offset(0x40_3000).unwrap();
        put_u32(&mut bytes, slot, iat);
        bytes
    }

    #[test]
    fn a_stale_binding_without_a_bound_directory_is_cleared() {
        for format in [Format::Pe32, Format::Pe32Plus] {
            // The address table still holds a name: the loader ignores the stamp.
            let bytes = stale_binding(format, 0x2060);
            let out = add_import(&bytes, ".reaimp", "hooks.dll", &["f"], None).unwrap();
            let found = imports(&out).unwrap();
            assert_eq!(found[0].dll, "KERNEL32.dll", "{format:?}");
            assert_eq!(found[0].functions, ["ExitProcess"]);
            assert_eq!(found[0].iat_rva, 0x3000);
            assert_eq!(found[1].dll, "hooks.dll");
            let layout = Layout::read(&out).unwrap();
            let pe = Pe::parse(&out).unwrap();
            let dir = layout.dir(&out, DIR_IMPORT).unwrap().0;
            let at = pe.va_to_offset(pe.image_base + u64::from(dir)).unwrap();
            assert_eq!(&out[at..at + 12], &[0; 12], "names, stamp and chain are 0");
            // An ordinal is no address either.
            let ordinal = stale_binding(Format::Pe32, 0x8000_0010);
            assert!(add_import(&ordinal, ".reaimp", "hooks.dll", &["f"], None).is_ok());
        }
    }

    #[test]
    fn a_genuinely_bound_image_is_refused() {
        // The address table holds a bound address, not a name.
        let bytes = stale_binding(Format::Pe32, 0x7700_1234);
        assert!(matches!(
            add_import(&bytes, ".reaimp", "hooks.dll", &["f"], None),
            Err(EditError::BoundWithoutNames { dll_rva: 0x2070 })
        ));
        // A bound import directory: the stamps are real, whatever the table holds.
        let mut bytes = stale_binding(Format::Pe32, 0x2060);
        Layout::read(&bytes)
            .unwrap()
            .set_dir(&mut bytes, DIR_BOUND_IMPORT, 0x200, 0x20);
        assert!(matches!(
            add_import(&bytes, ".reaimp", "hooks.dll", &["f"], None),
            Err(EditError::BoundWithoutNames { .. })
        ));
    }

    /// The owner's own SEGA Rally Revo exes (`SEGA Rally.exe`,
    /// `SEGA Rally_SSE1.exe`), read only, when `REA_SRR_GAME_DIR` names the
    /// game folder: their stale binding takes the import.
    #[test]
    fn the_real_sega_rally_exes_take_an_import() {
        let Some(dir) = std::env::var_os("REA_SRR_GAME_DIR") else {
            return;
        };
        for name in ["SEGA Rally.exe", "SEGA Rally_SSE1.exe"] {
            let bytes = std::fs::read(std::path::Path::new(&dir).join(name)).unwrap();
            let before = imports(&bytes).unwrap();
            let out = add_import(&bytes, ".reaimp", "hooks.dll", &["f"], None).unwrap();
            let after = imports(&out).unwrap();
            assert_eq!(after.len(), before.len() + 1, "{name}");
            assert_eq!(after[..before.len()], before[..], "{name}: old imports");
        }
    }

    #[test]
    fn names_are_checked() {
        let bytes = with_imports(Format::Pe32);
        assert!(matches!(
            add_import(&bytes, ".i", "", &["f"], None),
            Err(EditError::BadName(_))
        ));
        assert!(matches!(
            add_import(&bytes, ".i", "a.dll", &[], None),
            Err(EditError::BadName(_))
        ));
        assert!(matches!(
            add_import(&bytes, ".i", "a.dll", &["f\0g"], None),
            Err(EditError::BadName(_))
        ));
    }

    #[test]
    fn an_image_without_imports_gets_its_first() {
        let bytes = roomy(image(
            Format::Pe32,
            0x40_0000,
            &[(".text", 0x1000, &[0xc3], CODE)],
        ));
        assert!(imports(&bytes).unwrap().is_empty());
        let out = add_import(&bytes, ".reaimp", "hooks.dll", &["f"], None).unwrap();
        assert_eq!(imports(&out).unwrap()[0].functions, ["f"]);
    }

    #[test]
    fn the_base_is_fixed() {
        let mut bytes = with_imports(Format::Pe32);
        let at = Layout::read(&bytes).unwrap().optional + 70;
        put_u16(&mut bytes, at, 0x8140);
        assert!(fix_base(&mut bytes).unwrap());
        assert_eq!(u16_at(&bytes, at, "x").unwrap(), 0x8100);
        assert!(!fix_base(&mut bytes).unwrap());
    }
}
