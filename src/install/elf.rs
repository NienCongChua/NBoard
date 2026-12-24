//! Inspect the runtime dependencies of a release without executing it or
//! requiring binutils. Program headers survive stripping of section names.

#[derive(Debug, PartialEq, Eq)]
pub struct Abi<'a> {
    pub class: u8,
    pub endian: u8,
    pub machine: usize,
    pub arm_float: usize,
    pub libc: Option<&'a [u8]>,
}

pub struct Image<'a> {
    pub abi: Abi<'a>,
    pub loader: Option<&'a [u8]>,
}

fn slice(data: &[u8], offset: usize, size: usize) -> Option<&[u8]> {
    data.get(offset..)?.get(..size)
}

fn c_string(data: &[u8]) -> Option<&[u8]> {
    data.get(..data.iter().position(|&b| b == 0)?)
}

pub fn inspect(file: &[u8]) -> Option<Image<'_>> {
    if !file.starts_with(b"\x7fELF") {
        return None;
    }
    let class = *file.get(4)?;
    let endian = *file.get(5)?;
    let (width, phsize, fields) = match class {
        1 => (4, 32, 42),
        2 => (8, 56, 54),
        _ => return None,
    };
    let read = |data: &[u8], offset, size| {
        let bytes = slice(data, offset, size)?;
        let mut buf = [0; 8];
        match endian {
            1 => buf[..size].copy_from_slice(bytes),
            2 => buf[..size]
                .iter_mut()
                .zip(bytes.iter().rev())
                .for_each(|(a, b)| *a = *b),
            _ => return None,
        }
        usize::try_from(u64::from_le_bytes(buf)).ok()
    };
    if !matches!(read(file, 16, 2)?, 2 | 3) || read(file, fields, 2)? != phsize {
        return None;
    }
    let machine = read(file, 18, 2)?;
    let arm_float = if machine == 40 && class == 1 {
        read(file, 36, 4)? & 0x600 // EF_ARM_ABI_FLOAT_SOFT / HARD
    } else {
        0
    };
    let start = read(file, 24 + width, width)?;
    let count = read(file, fields + 2, 2)?;
    let headers = slice(file, start, count * phsize)?.chunks_exact(phsize);
    let segment = |h: &[u8]| slice(file, read(h, width, width)?, read(h, 4 * width, width)?);
    let mut dynamic = None;
    let mut loader = None;
    let mut loaded = false;
    for h in headers.clone() {
        match read(h, 0, 4)? {
            1 => {
                segment(h)?; // PT_LOAD must fit even if the dynamic table is intact.
                loaded = true;
            }
            2 => dynamic = Some(segment(h)?),
            3 => loader = Some(c_string(segment(h)?)?),
            _ => {}
        }
    }
    if !loaded {
        return None;
    }
    let mut libc = None;
    if let Some(data) = dynamic {
        let mut address = None;
        let mut size = None;
        let mut names = Vec::new();
        for pair in data.chunks_exact(2 * width) {
            let value = || read(pair, width, width);
            match read(pair, 0, width)? {
                0 => break,
                1 => names.push(value()?),     // DT_NEEDED
                5 => address = Some(value()?), // DT_STRTAB
                10 => size = Some(value()?),   // DT_STRSZ
                _ => {}
            }
        }
        if !names.is_empty() {
            // DT_STRTAB is a virtual address, not a file offset.
            let strings = headers.filter(|h| read(h, 0, 4) == Some(1)).find_map(|h| {
                let offset = address?.checked_sub(read(h, 2 * width, width)?)?;
                slice(segment(h)?, offset, size?)
            })?;
            for offset in names {
                let name = c_string(strings.get(offset..)?)?;
                let is_libc = name == b"libc.so"
                    || name.starts_with(b"libc.so.")
                    || name.starts_with(b"libc.musl-");
                if is_libc && libc.replace(name).is_some() {
                    return None;
                }
            }
            libc?;
        }
    }
    Some(Image {
        abi: Abi {
            class,
            endian,
            machine,
            arm_float,
            libc,
        },
        loader,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_current_image_and_reject_truncated_headers() {
        let file = std::fs::read(std::env::current_exe().unwrap()).unwrap();
        let image = inspect(&file).unwrap();
        assert_eq!(
            image.abi.class,
            if cfg!(target_pointer_width = "64") {
                2
            } else {
                1
            }
        );
        assert_eq!(image.loader.is_some(), image.abi.libc.is_some());
        for len in 0..128 {
            assert!(inspect(&file[..len]).is_none());
        }
        let mut broken = file;
        broken[28..40].fill(0xff);
        assert!(inspect(&broken).is_none());
    }
}
