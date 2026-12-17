//! The disc drive (`/dev/di`), served from the extracted game partition.
//!
//! The game reads by offset into the decrypted partition. The partition's file table says which
//! file occupies which range, so a read is answered from the extracted files on the host.

use super::es::Title;
use super::{Buf, Device, Reply};
use crate::log_at;
use sb4_disc::Fst;
use sb4_runtime::Mem;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Result codes of the drive service.
mod result {
    pub const SUCCESS: i32 = 1;
    pub const DRIVE_ERROR: i32 = 2;
    pub const COVER_CLOSED: i32 = 4;
    pub const SECURITY_ERROR: i32 = 32;
    pub const BAD_ARGUMENT: i32 = 128;
}

mod command {
    pub const INQUIRY: u32 = 0x12;
    pub const READ_DISC_ID: u32 = 0x70;
    pub const READ: u32 = 0x71;
    pub const WAIT_FOR_COVER_CLOSE: u32 = 0x79;
    pub const GET_COVER_REGISTER: u32 = 0x7A;
    pub const GET_COVER_STATUS: u32 = 0x88;
    pub const OPEN_PARTITION: u32 = 0x8B;
    pub const UNENCRYPTED_READ: u32 = 0x8D;
    pub const GET_STATUS_REGISTER: u32 = 0x95;
    pub const GET_CONTROL_REGISTER: u32 = 0x96;
    pub const READ_DVD_PHYSICAL: u32 = 0x80;
    pub const READ_DVD_COPYRIGHT: u32 = 0x81;
    pub const READ_DVD_DISC_KEY: u32 = 0x82;
    pub const REPORT_KEY: u32 = 0xA4;
    pub const READ_DVD: u32 = 0xD0;
    pub const READ_DVD_CONFIG: u32 = 0xD1;
    pub const READ_DISC_BCA: u32 = 0xDA;
    pub const REQUEST_ERROR: u32 = 0xE0;
}

/// Drive error code for a command the drive does not accept.
const ERROR_INVALID_COMMAND: u32 = 0x0005_2000;
/// Drive error code for a read past the end of the disc.
const ERROR_BLOCK_OUT_OF_BOUNDS: u32 = 0x0005_2100;
/// End of the unencrypted system area, in 4-byte units.
const SYSTEM_AREA_END: u32 = 0x14000;

/// A byte range of the partition backed by a host file.
struct Extent {
    start: u64,
    len: u64,
    path: PathBuf,
}

pub struct DiscDrive {
    extents: Vec<Extent>,
    open: HashMap<usize, File>,
    header: Vec<u8>,
    region: Vec<u8>,
    title: Arc<Title>,
    /// Error code of the last refused command, reported once by "request error".
    last_error: u32,
    /// The extent read last, so that [`crate::stage`] looks at each file once a read of it.
    last_read: Option<usize>,
}

fn be32(b: &[u8], off: usize) -> u32 {
    b.get(off..off + 4).map_or(0, |s| u32::from_be_bytes(s.try_into().unwrap()))
}

impl DiscDrive {
    pub fn new(disc: &Path, title: Arc<Title>) -> std::io::Result<DiscDrive> {
        let sys = disc.join("sys");
        let boot = std::fs::read(sys.join("boot.bin"))?;
        let fst_bytes = std::fs::read(sys.join("fst.bin"))?;
        let fst = Fst::parse(&fst_bytes)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
        let len = |p: &Path| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);

        let mut extents = Vec::with_capacity(fst.files.len() + 5);
        let mut system = |start: u64, name: &str| {
            let path = sys.join(name);
            extents.push(Extent { start, len: len(&path), path });
        };
        system(0, "boot.bin");
        system(0x440, "bi2.bin");
        system(0x2440, "apploader.img");
        system((be32(&boot, 0x420) as u64) << 2, "main.dol");
        system((be32(&boot, 0x424) as u64) << 2, "fst.bin");
        for file in &fst.files {
            extents.push(Extent { start: file.offset, len: file.size as u64, path: disc.join("files").join(&file.path) });
        }
        // A file the disc lists that is not in the folder reads as zeros, and the game is likely
        // to stop where it needs it: said in the log at the start, not only when it is read.
        let listed: Vec<(String, PathBuf, u64)> =
            fst.files.iter().map(|file| (file.path.clone(), disc.join("files").join(&file.path), file.size as u64)).collect();
        let folder = disc.to_path_buf();
        let _ = std::thread::Builder::new().name("disc-files".into()).spawn(move || {
            let wrong: Vec<&str> = listed
                .iter()
                .filter(|(_, path, len)| std::fs::metadata(path).map(|m| m.len()).ok().is_none_or(|found| found < *len))
                .map(|(name, _, _)| name.as_str())
                .collect();
            if let Some(first) = wrong.first() {
                eprintln!(
                    "[disc] {} of the disc's {} files {} missing or cut short in {}, such as {first}: the game reads zeros in {} place and may stop there. Extract the game again.",
                    wrong.len(),
                    listed.len(),
                    if wrong.len() == 1 { "is" } else { "are" },
                    folder.display(),
                    if wrong.len() == 1 { "its" } else { "their" }
                );
            }
        });
        extents.sort_by_key(|e| e.start);

        Ok(DiscDrive {
            extents,
            open: HashMap::new(),
            header: std::fs::read(disc.join("disc").join("header.bin")).unwrap_or_else(|_| boot.clone()),
            region: std::fs::read(disc.join("disc").join("region.bin")).unwrap_or_default(),
            title,
            last_error: 0,
            last_read: None,
        })
    }

    /// Reads `len` bytes of the decrypted partition at `offset`. Gaps between files read as zero.
    fn read(&mut self, offset: u64, len: usize) -> Vec<u8> {
        let reading = sb4_perf::timing();
        let out = self.read_files(offset, len);
        sb4_perf::slow("disc read", reading);
        out
    }

    fn read_files(&mut self, offset: u64, len: usize) -> Vec<u8> {
        let mut out = vec![0u8; len];
        let end = offset + len as u64;
        // First extent that could overlap: the last one starting at or before `offset`.
        let first = self.extents.partition_point(|e| e.start <= offset).saturating_sub(1);
        for index in first..self.extents.len() {
            let (start, extent_len) = (self.extents[index].start, self.extents[index].len);
            if start >= end {
                break;
            }
            let from = offset.max(start);
            let to = end.min(start + extent_len);
            if from >= to {
                continue;
            }
            if self.open.len() > 32 && !self.open.contains_key(&index) {
                self.open.clear();
            }
            if !self.open.contains_key(&index) {
                match File::open(&self.extents[index].path) {
                    Ok(file) => {
                        self.open.insert(index, file);
                    }
                    Err(e) => {
                        log_at!(1, "[disc] cannot open {}: {e}", self.extents[index].path.display());
                        continue;
                    }
                }
            }
            if self.last_read != Some(index) {
                self.last_read = Some(index);
                crate::stage::read(&self.extents[index].path);
            }
            log_at!(2, "[disc]   {:#x} bytes of {}", to - from, self.extents[index].path.display());
            let file = self.open.get_mut(&index).unwrap();
            let dest = &mut out[(from - offset) as usize..(to - offset) as usize];
            if file.seek(SeekFrom::Start(from - start)).is_err() || file.read_exact(dest).is_err() {
                log_at!(1, "[disc] short read from {}", self.extents[index].path.display());
            }
        }
        out
    }

    /// Reads outside the partition: the disc header, the partition table and region settings.
    fn read_unencrypted(&self, offset: u64, len: usize) -> Vec<u8> {
        let mut out = vec![0u8; len];
        let mut place = |start: u64, data: &[u8]| {
            let end = start + data.len() as u64;
            let from = offset.max(start);
            let to = (offset + len as u64).min(end);
            if from < to {
                out[(from - offset) as usize..(to - offset) as usize]
                    .copy_from_slice(&data[(from - start) as usize..(to - start) as usize]);
            }
        };
        place(0, &self.header);
        // One partition group holding the game partition.
        let mut table = Vec::new();
        for word in [1u32, 0x40020 >> 2, 0, 0, 0, 0, 0, 0, 0x0F80_0000 >> 2, 0] {
            table.extend(word.to_be_bytes());
        }
        place(0x40000, &table);
        place(0x4E000, &self.region);
        out
    }
}

impl Device for DiscDrive {
    fn ioctl(&mut self, mem: Mem, request: u32, input: Buf, output: Buf) -> Reply {
        let arg = |i: u32| if input.len >= 4 * (i + 1) { mem.r32(input.addr + 4 * i) } else { 0 };
        let put = |data: &[u8]| {
            let len = data.len().min(output.len as usize);
            if len > 0 {
                mem.write_bytes(output.addr, &data[..len]);
            }
        };
        let code = match request {
            command::UNENCRYPTED_READ if arg(2).saturating_add(arg(1).div_ceil(4)) > SYSTEM_AREA_END => {
                // The only other places software may read raw are the last sectors of each
                // layer, where a genuine pressed disc has nothing: the drive reports an error,
                // and software treats a successful read there as a sign of a copied disc.
                let position = arg(2);
                let layer_end = (0x460A_0000..0x460A_0008).contains(&position)
                    || (0x7ED4_0000..0x7ED4_0008).contains(&position);
                log_at!(2, "[disc] raw read past the system area at {:#x}", (position as u64) << 2);
                if layer_end {
                    self.last_error = ERROR_BLOCK_OUT_OF_BOUNDS;
                    result::DRIVE_ERROR
                } else {
                    result::SECURITY_ERROR
                }
            }
            command::READ | command::UNENCRYPTED_READ => {
                let (len, offset) = (arg(1), (arg(2) as u64) << 2);
                if len > output.len || !Mem::is_ram(output.addr, len) {
                    log_at!(1, "[disc] read of {len:#x} bytes does not fit its buffer");
                    return Reply::Now(result::BAD_ARGUMENT);
                }
                log_at!(2, "[disc] read {len:#x} bytes at {offset:#x} to {:08x}", output.addr);
                let data = if request == command::READ {
                    self.read(offset, len as usize)
                } else {
                    self.read_unencrypted(offset, len as usize)
                };
                mem.write_bytes(output.addr, &data);
                result::SUCCESS
            }
            command::READ_DISC_ID => {
                put(&self.header[..self.header.len().min(0x20)]);
                result::SUCCESS
            }
            command::INQUIRY => {
                let mut info = [0u8; 0x20];
                info[2..4].copy_from_slice(&2u16.to_be_bytes());
                info[4..8].copy_from_slice(&0x2008_0714u32.to_be_bytes());
                put(&info);
                result::SUCCESS
            }
            // 2 = cover closed with a disc in the drive.
            command::GET_COVER_STATUS => {
                put(&2u32.to_be_bytes());
                result::SUCCESS
            }
            command::GET_COVER_REGISTER | command::GET_STATUS_REGISTER | command::GET_CONTROL_REGISTER => {
                put(&0u32.to_be_bytes());
                result::SUCCESS
            }
            command::REQUEST_ERROR => {
                put(&std::mem::take(&mut self.last_error).to_be_bytes());
                result::SUCCESS
            }
            command::WAIT_FOR_COVER_CLOSE => result::COVER_CLOSED,
            // DVD-video structure reads and key reports are refused by a retail drive holding a
            // game disc. Software relies on that refusal to tell genuine hardware from copies.
            command::REPORT_KEY
            | command::READ_DVD_PHYSICAL
            | command::READ_DVD_COPYRIGHT
            | command::READ_DVD_DISC_KEY
            | command::READ_DVD
            | command::READ_DVD_CONFIG
            | command::READ_DISC_BCA => {
                log_at!(2, "[disc] refused command {request:#x}");
                self.last_error = ERROR_INVALID_COMMAND;
                result::DRIVE_ERROR
            }
            // Reset, spin-up flags, interrupt masks, seek, stop motor, audio config: no effect.
            _ => {
                log_at!(2, "[disc] command {request:#x}");
                result::SUCCESS
            }
        };
        Reply::Now(code)
    }

    fn ioctlv(&mut self, mem: Mem, request: u32, _inputs: &[Buf], outputs: &[Buf]) -> Reply {
        if request == command::OPEN_PARTITION {
            // The drive hands back the partition's title metadata.
            if let Some(out) = outputs.first() {
                let tmd = self.title.raw_tmd();
                let len = tmd.len().min(out.len as usize);
                mem.write_bytes(out.addr, &tmd[..len]);
            }
            log_at!(2, "[disc] open partition");
            return Reply::Now(result::SUCCESS);
        }
        log_at!(1, "[disc] unhandled vector command {request:#x}");
        Reply::Now(result::BAD_ARGUMENT)
    }
}
