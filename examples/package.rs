//! Build Alpine desktop targets, or package the prebuilt release matrix or only
//! the build of this machine offline.
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{fs, io};

#[path = "../src/install/elf.rs"]
mod elf;

const DOCS: &[&str] = &["README.md", "LICENSE", "THIRD-PARTY.md"];
const TARGETS: &[(&str, u8, usize, &str, &str, &str)] = &[
    (
        "x86_64",
        2,
        62,
        "/lib64/ld-linux-x86-64.so.2",
        "x86_64",
        "x86_64",
    ),
    ("i686", 1, 3, "/lib/ld-linux.so.2", "i386", "x86"),
    (
        "aarch64",
        2,
        183,
        "/lib/ld-linux-aarch64.so.1",
        "aarch64",
        "aarch64",
    ),
    ("armv7", 1, 40, "/lib/ld-linux-armhf.so.3", "armhf", "armv7"),
];

struct Stage(PathBuf);
impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(cmd: &mut Command) -> io::Result<Vec<u8>> {
    let out = cmd.output()?;
    if !out.status.success() {
        return Err(io::Error::other(format!(
            "{cmd:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        )));
    }
    Ok(out.stdout)
}

fn archive(stage: &Path, name: &str) -> io::Result<()> {
    for doc in DOCS {
        fs::copy(doc, stage.join(name).join(doc))?;
    }
    run(Command::new("tar")
        .current_dir(stage)
        .args([
            "--sort=name",
            "--mtime=@0",
            "--owner=0",
            "--group=0",
            "--numeric-owner",
            "--mode=u+rwX,go+rX,go-w",
            "-czf",
        ])
        .arg(format!("{name}.tar.gz"))
        .arg(name))?;
    Ok(())
}

// Rustup's musl targets default to static linkage, which cannot load a GTK
// module into the system process. Keep those CLI builds in target/portable.
fn alpine(root: &Path) -> io::Result<()> {
    let root = root.canonicalize()?;
    for &(cpu, _, _, _, loader, arch) in TARGETS {
        let sys = root.join(arch);
        let interp = format!("/lib/ld-musl-{loader}.so.1");
        for file in [&interp[1..], "usr/lib/libc.so", "usr/lib/libgcc_s.so"] {
            if !sys.join(file).is_file() {
                return Err(io::Error::other(format!(
                    "Missing {}",
                    sys.join(file).display()
                )));
            }
        }
        let abi = if cpu == "armv7" { "eabihf" } else { "" };
        let target = format!("{cpu}-unknown-linux-musl{abi}");
        let sys = sys
            .to_str()
            .ok_or_else(|| io::Error::other("Use UTF-8 sysroot paths"))?;
        let flags = [
            "-C",
            "target-feature=-crt-static",
            "-C",
            "link-self-contained=yes",
            "-C",
            &format!("link-arg=--dynamic-linker={interp}"),
            "-L",
            &format!("native={sys}/usr/lib"),
            "-L",
            &format!("native={sys}/lib"),
        ]
        .join("\x1f");
        let linker = format!(
            "CARGO_TARGET_{}_LINKER",
            target.to_uppercase().replace('-', "_")
        );
        let status = Command::new(env!("CARGO"))
            .args([
                "build",
                "--offline",
                "--locked",
                "--release",
                "--workspace",
                "--target",
                &target,
            ])
            .env("CARGO_TARGET_DIR", "target/alpine")
            .env("CARGO_ENCODED_RUSTFLAGS", flags)
            .env(linker, "rust-lld")
            .status()?;
        if !status.success() {
            return Err(io::Error::other(format!(
                "Alpine build failed for {target}"
            )));
        }
    }
    Ok(())
}

/// The programs of a desktop package, checked against what it is named after.
fn collect(
    from: &Path,
    out: &Path,
    bins: &[&str],
    expected: &elf::Abi,
    loader: Option<&[u8]>,
) -> io::Result<()> {
    for bin in bins {
        let file = from.join(bin);
        let bytes = fs::read(&file)?;
        let wanted = if bin.ends_with(".so") { None } else { loader };
        if !elf::inspect(&bytes).is_some_and(|e| e.abi == *expected && e.loader == wanted) {
            return Err(io::Error::other(format!(
                "Wrong ELF architecture, loader or libc: {file:?}"
            )));
        }
        fs::copy(&file, out.join(bin))?;
    }
    Ok(())
}

const DESKTOP: &[&str] = &[
    "nboard",
    "libnboard_gtk.so",
    "nboard-qt",
    "nboard-xim",
    "nboard-wayland",
];

/// One package in `dist`, from the programs in `from`.
fn single(
    name: &str,
    from: &Path,
    bins: &[&str],
    expected: &elf::Abi,
    loader: Option<&[u8]>,
) -> io::Result<()> {
    let dist = Path::new("dist");
    fs::create_dir_all(dist)?;
    let dir = dist.join(format!(".stage-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let stage = Stage(dir);
    let out = stage.0.join(name);
    fs::create_dir(&out)?;
    collect(from, &out, bins, expected, loader)?;
    // The Rust of a distribution keeps these elsewhere or not at all.
    let notices = notices()?;
    if notices.is_file() {
        fs::copy(notices, out.join("RUST-LIBRARY-NOTICES.html"))?;
    }
    archive(&stage.0, name)?;
    let file = format!("{name}.tar.gz");
    fs::rename(stage.0.join(&file), dist.join(&file))
}

fn notices() -> io::Result<PathBuf> {
    let sdk = run(Command::new("rustc").args(["--print", "sysroot"]))?;
    let sys = String::from_utf8_lossy(&sdk);
    Ok(Path::new(sys.trim()).join("share/doc/rust/COPYRIGHT-library.html"))
}

/// The static program for text, which needs nothing of the system.
fn cli(target: &str) -> io::Result<()> {
    let known = |t: &&(&str, u8, usize, &str, &str, &str)| {
        target.starts_with(&format!("{}-unknown-linux-musl", t.0))
    };
    let &(cpu, class, machine, ..) = TARGETS
        .iter()
        .find(known)
        .ok_or_else(|| io::Error::other(format!("No packages for {target}")))?;
    let arm = cpu == "armv7";
    let expected = elf::Abi {
        class,
        endian: 1,
        machine,
        arm_float: if arm { 0x400 } else { 0 },
        libc: None,
    };
    let name = format!(
        "nboard-{}-{cpu}-linux-musl{}-cli",
        env!("CARGO_PKG_VERSION"),
        if arm { "eabihf" } else { "" }
    );
    let from = Path::new("target").join(target).join("release");
    single(&name, &from, &DESKTOP[..1], &expected, None)
}

/// The build in `target/release`, made on the system it is for.
fn native() -> io::Result<()> {
    let cpu = match std::env::consts::ARCH {
        "x86" => "i686",
        "arm" => "armv7",
        other => other,
    };
    let &(cpu, class, machine, gnu_ld, musl_ld, alpine) = TARGETS
        .iter()
        .find(|t| t.0 == cpu)
        .ok_or_else(|| io::Error::other(format!("No packages for {cpu}")))?;
    let musl = cfg!(target_env = "musl");
    let musl_lib = format!("libc.musl-{alpine}.so.1");
    let interpreter = format!("/lib/ld-musl-{musl_ld}.so.1");
    let (libc, needed, loader) = if musl {
        ("musl", musl_lib.as_bytes(), interpreter.as_bytes())
    } else {
        ("gnu", b"libc.so.6".as_slice(), gnu_ld.as_bytes())
    };
    let expected = elf::Abi {
        class,
        endian: 1,
        machine,
        arm_float: if cpu == "armv7" { 0x400 } else { 0 },
        libc: Some(needed),
    };
    let abi = if cpu == "armv7" { "eabihf" } else { "" };
    let name = format!(
        "nboard-{}-{cpu}-linux-{libc}{abi}",
        env!("CARGO_PKG_VERSION")
    );
    let from = Path::new("target/release");
    single(&name, from, DESKTOP, &expected, Some(loader))
}

fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match args.as_slice() {
        [] => {}
        [cmd] if cmd == "--native" => return native(),
        [cmd, target] if cmd == "--cli" => {
            let target = target.to_str().unwrap_or_default();
            return cli(target);
        }
        [cmd, root] if cmd == "--alpine" => return alpine(Path::new(root)),
        _ => {
            return Err(io::Error::other(
                "Usage: package [--native | --cli TARGET | --alpine SYSROOTS]",
            ))
        }
    }
    let base = concat!("nboard-", env!("CARGO_PKG_VERSION"));
    let dist = Path::new("dist");
    fs::create_dir_all(dist)?;
    let dir = dist.join(format!(".stage-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let stage = Stage(dir);
    let root = &stage.0;
    let notices = notices()?;
    for &(cpu, class, machine, gnu_ld, musl_ld, alpine) in TARGETS {
        for (libc, suffix, build) in [
            ("gnu", "", "portable"),
            ("musl", "", "alpine"),
            ("musl", "-cli", "portable"),
        ] {
            let abi = if cpu == "armv7" { "eabihf" } else { "" };
            let musl_lib = format!("libc.musl-{alpine}.so.1");
            let interpreter = format!("/lib/ld-musl-{musl_ld}.so.1");
            let (needed, loader) = match (libc, suffix) {
                ("gnu", _) => (Some(b"libc.so.6".as_slice()), Some(gnu_ld.as_bytes())),
                (_, "-cli") => (None, None),
                _ => (Some(musl_lib.as_bytes()), Some(interpreter.as_bytes())),
            };
            let expected = elf::Abi {
                class,
                endian: 1,
                machine,
                arm_float: if cpu == "armv7" { 0x400 } else { 0 },
                libc: needed,
            };
            let name = format!("{base}-{cpu}-linux-{libc}{abi}{suffix}");
            let out = root.join(&name);
            fs::create_dir(&out)?;
            let dir = format!("target/{build}/{cpu}-unknown-linux-{libc}{abi}/release");
            let bins = if suffix == "-cli" {
                &DESKTOP[..1]
            } else {
                DESKTOP
            };
            collect(Path::new(&dir), &out, bins, &expected, loader)?;
            fs::copy(&notices, out.join("RUST-LIBRARY-NOTICES.html"))?;
            archive(root, &name)?;
        }
    }
    let name = format!("{base}-source");
    let out = root.join(&name);
    fs::create_dir(&out)?;
    for file in [
        ".gitignore",
        "Cargo.toml",
        "Cargo.lock",
        "Makefile",
        "gtk/Cargo.toml",
        "qt/Cargo.toml",
        "xim/Cargo.toml",
        "wayland/Cargo.toml",
    ] {
        let dest = out.join(file);
        fs::create_dir_all(dest.parent().unwrap())?;
        fs::copy(file, dest)?;
    }
    for dir in [
        "examples",
        "src",
        "src/install",
        "tests",
        "tests/gui",
        "gtk/src",
        "gtk/src/webkit",
        "qt/src",
        "xim/src",
        "wayland/src",
    ] {
        fs::create_dir_all(out.join(dir))?;
        for entry in fs::read_dir(dir)? {
            let e = entry?;
            if e.file_type()?.is_file()
                && e.path()
                    .extension()
                    .is_some_and(|x| x == "rs" || x == "txt")
            {
                fs::copy(e.path(), out.join(e.path()))?;
            }
        }
    }
    archive(root, &name)?;
    for entry in fs::read_dir(root)? {
        let e = entry?;
        if e.file_type()?.is_file() {
            fs::rename(e.path(), dist.join(e.file_name()))?;
        }
    }
    let mut names = Vec::new();
    for entry in fs::read_dir(dist)? {
        let e = entry?;
        let name = e.file_name();
        let s = name.to_string_lossy();
        if e.file_type()?.is_file() && s.starts_with("nboard-") && s.ends_with(".tar.gz") {
            names.push(name);
        }
    }
    names.sort();
    let sums = run(Command::new("sha256sum").current_dir(dist).args(names))?;
    fs::write(root.join("SHA256SUMS"), sums)?;
    fs::rename(root.join("SHA256SUMS"), dist.join("SHA256SUMS"))
}
