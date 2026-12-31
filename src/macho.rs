use object::{
    LittleEndian,
    macho::{
        CPU_SUBTYPE_ARM64_ALL, CPU_SUBTYPE_X86_64_ALL, CPU_TYPE_ARM64, CPU_TYPE_X86_64, FatArch32,
        MH_EXECUTE, MachHeader64,
    },
    read::{
        ReadCache, ReadRef,
        macho::{FatArch, MachHeader, MachOFatFile32},
    },
};
use std::fs::File;

/// Require one 64-bit executable each for arm64 and x86_64, without running them.
pub(crate) fn verify_universal_executable(file: File) -> Result<(), String> {
    let data = ReadCache::new(file);
    let image = MachOFatFile32::parse(&data)
        .map_err(|error| format!("Expected a universal Mach-O executable: {error}"))?;
    let slices = image.arches();
    for (name, cpu, subtype) in [
        ("arm64", CPU_TYPE_ARM64, CPU_SUBTYPE_ARM64_ALL),
        ("x86_64", CPU_TYPE_X86_64, CPU_SUBTYPE_X86_64_ALL),
    ] {
        let slice = slices
            .iter()
            .find(|slice| slice.cputype() == cpu && slice.cpusubtype().id() == subtype)
            .filter(|_| slices.len() == 2)
            .ok_or("Expected exactly arm64 and x86_64 Mach-O slices")?;
        verify_slice(&data, slice).map_err(|error| format!("{name}: {error}"))?;
    }
    Ok(())
}

fn verify_slice(data: &ReadCache<File>, slice: &FatArch32) -> Result<(), String> {
    let (offset, size) = slice.file_range();
    let length = data.len().map_err(|()| "Could not read the image length")?;
    if offset + size > length {
        return Err("Truncated Mach-O slice".into());
    }
    let image = data.range(offset, size);
    let header = MachHeader64::<LittleEndian>::parse(image, 0)
        .ok()
        .filter(|header| {
            header.is_little_endian()
                && header.filetype(LittleEndian) == MH_EXECUTE
                && header.cputype(LittleEndian) == slice.cputype()
                && header.cpusubtype(LittleEndian).id() == slice.cpusubtype().id()
        })
        .ok_or("Expected a 64-bit Mach-O executable matching the slice")?;
    let mut commands = header
        .load_commands(LittleEndian, image, 0)
        .map_err(|error| error.to_string())?;
    while commands
        .next()
        .map_err(|error| error.to_string())?
        .is_some()
    {}
    Ok(())
}
