// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs;
use std::mem::size_of;

fn main() {
    use zold_arm_ikernel::loader::macho::*;

    let mut buf = Vec::new();

    const GUEST_BASE: u64 = 0x100000000;

    let guest_code: [u8; 56] = [
        // write(1, msg, 18)
        0x20, 0x00, 0x80, 0xd2,  // mov x0, #1
        0x08, 0x00, 0x00, 0x10,  // adr x1, #8
        0x52, 0x04, 0x80, 0xd2,  // mov x2, #18
        0x28, 0x01, 0x00, 0xd2,  // mov x8, #4
        0x01, 0x10, 0x20, 0xd4,  // brk #0x80
        
        // exit(0)
        0x00, 0x00, 0x80, 0xd2,  // mov x0, #0
        0x28, 0x00, 0x80, 0xd2,  // mov x8, #1
        0x01, 0x10, 0x20, 0xd4,  // brk #0x80
        
        // "hello from guest\n" (18 bytes)
        0x68, 0x65, 0x6c, 0x6c, 0x6f, 0x20, 0x66, 0x72,
        0x6f, 0x6d, 0x20, 0x67, 0x75, 0x65, 0x73, 0x74,
        0x0a, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];

    let header = MachHeader64 {
        magic: MH_MAGIC_64_LE,
        cputype: CPU_TYPE_ARM64,
        cpusubtype: CPU_SUBTYPE_ARM64_ALL,
        filetype: FT_EXECUTE,
        ncmds: 2,
        sizeofcmds: (size_of::<LoadCommand>() + size_of::<SegmentCommand64>() + 
                     size_of::<LoadCommand>() + size_of::<EntryPointCommand>()) as u32,
        flags: 0,
        reserved: 0,
    };
    unsafe {
        buf.extend_from_slice(std::slice::from_raw_parts(
            &header as *const MachHeader64 as *const u8,
            size_of::<MachHeader64>(),
        ));
    }

    let seg_load_cmd = LoadCommand {
        cmd: LC_SEGMENT_64,
        cmdsize: (size_of::<LoadCommand>() + size_of::<SegmentCommand64>()) as u32,
    };
    unsafe {
        buf.extend_from_slice(std::slice::from_raw_parts(
            &seg_load_cmd as *const LoadCommand as *const u8,
            size_of::<LoadCommand>(),
        ));
    }

    let header_and_loadcmds_size = size_of::<MachHeader64>() + 
        (size_of::<LoadCommand>() + size_of::<SegmentCommand64>()) + 
        (size_of::<LoadCommand>() + size_of::<EntryPointCommand>());

    let mut segname = [0u8; 16];
    segname[..b"__TEXT".len()].copy_from_slice(b"__TEXT");
    let seg = SegmentCommand64 {
        cmd: LC_SEGMENT_64,
        cmdsize: size_of::<SegmentCommand64>() as u32,
        segname,
        vmaddr: GUEST_BASE + 0x1000,
        vmsize: 0x1000,
        fileoff: header_and_loadcmds_size as u64,
        filesize: guest_code.len() as u64,
        maxprot: 7,
        initprot: 5,
        nsects: 0,
        flags: 0,
    };
    unsafe {
        buf.extend_from_slice(std::slice::from_raw_parts(
            &seg as *const SegmentCommand64 as *const u8,
            size_of::<SegmentCommand64>(),
        ));
    }

    let main_load_cmd = LoadCommand {
        cmd: LC_MAIN,
        cmdsize: (size_of::<LoadCommand>() + size_of::<EntryPointCommand>()) as u32,
    };
    unsafe {
        buf.extend_from_slice(std::slice::from_raw_parts(
            &main_load_cmd as *const LoadCommand as *const u8,
            size_of::<LoadCommand>(),
        ));
    }

    let main_cmd = EntryPointCommand {
        cmd: LC_MAIN,
        cmdsize: size_of::<EntryPointCommand>() as u32,
        entryoff: 0,
        stacksize: 0,
    };
    unsafe {
        buf.extend_from_slice(std::slice::from_raw_parts(
            &main_cmd as *const EntryPointCommand as *const u8,
            size_of::<EntryPointCommand>(),
        ));
    }

    while buf.len() % 16 != 0 {
        buf.push(0);
    }
    buf.extend_from_slice(&guest_code);

    while buf.len() % 16 != 0 {
        buf.push(0);
    }

    fs::write("test_guest.bin", &buf).expect("Falha ao escrever arquivo");
    println!("Mach-O de teste escrito: test_guest.bin ({} bytes)", buf.len());
}