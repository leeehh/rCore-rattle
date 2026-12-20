use std::collections::BTreeMap;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "Usage: rs2rt [--check] <file.rs|source-dir> --out-dir <dir>";
const HELP: &str = "Convert Rust annotations to Rattle in a separate, dedicated directory.
Module paths are preserved, with child/mod.rs written as child.rt.
Use a directory containing only the expected .rt files. Extra files and
symlinks are rejected. --check reports missing or stale files without writing.";

fn usage_error() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let path_arg = |s: &OsString| !s.is_empty() && !s.as_encoded_bytes().starts_with(b"-");
    let (mut input, mut output, mut check) = (None, None, false);
    let mut args = env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("-h" | "--help") => {
                println!("{USAGE}\n\n{HELP}");
                return ExitCode::SUCCESS;
            }
            Some("--check") if !check => check = true,
            Some("--out-dir") if output.is_none() => {
                let Some(path) = args.next().filter(path_arg) else {
                    return usage_error();
                };
                output = Some(path);
            }
            _ if input.is_none() && path_arg(&arg) => input = Some(arg),
            _ => return usage_error(),
        }
    }
    let (Some(input), Some(output)) = (input, output) else {
        return usage_error();
    };
    match run(Path::new(&input), Path::new(&output), check) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn at<T>(path: &Path, result: io::Result<T>) -> Result<T, String> {
    result.map_err(|err| format!("{}: {err}", path.display()))
}

// The output may not exist yet. Resolve ".." without crossing any symlink.
fn absolute(path: &Path) -> Result<PathBuf, String> {
    let mut resolved = at(path, env::current_dir())?;
    for part in path.components() {
        if part == Component::ParentDir {
            resolved.pop();
        } else {
            resolved.push(part);
            if resolved.is_symlink() {
                return Err(format!("{}: symlink not allowed", resolved.display()));
            }
        }
    }
    Ok(resolved)
}

fn files(root: &Path) -> Result<Vec<PathBuf>, String> {
    let mut dirs = vec![root.to_owned()];
    let mut files = Vec::new();
    while let Some(dir) = dirs.pop() {
        for entry in at(&dir, fs::read_dir(&dir))? {
            let entry = at(&dir, entry)?;
            let path = entry.path();
            let kind = at(&path, entry.file_type())?;
            if kind.is_dir() && path.extension().is_none_or(|ext| ext != "rt") {
                dirs.push(path);
            } else if kind.is_file() {
                files.push(path);
            } else {
                return Err(format!(
                    "{}: symlink, special file or .rt directory not allowed",
                    path.display()
                ));
            }
        }
    }
    files.sort();
    Ok(files)
}

fn module_path(relative: &Path) -> PathBuf {
    // Rattle resolves "mod child;" as child.rt, not child/mod.rt.
    if relative.ends_with("mod.rs") && relative != Path::new("mod.rs") {
        relative.parent().unwrap().with_added_extension("rt")
    } else {
        relative.with_extension("rt")
    }
}

fn run(input: &Path, output: &Path, check: bool) -> Result<(), String> {
    let input = absolute(input)?;
    let output = absolute(output)?;
    if output.starts_with(&input) || input.starts_with(&output) {
        return Err("input and output must be separate trees".into());
    }
    let (base, sources) = if input.is_dir() {
        (input.as_path(), files(&input)?)
    } else if input.is_file() {
        (input.parent().unwrap(), vec![input.clone()])
    } else {
        return Err(format!("{}: expected a file or directory", input.display()));
    };

    // Validate every source and destination before publishing the first file.
    let mut generated = BTreeMap::new();
    for src in sources {
        match src.extension().and_then(|ext| ext.to_str()) {
            Some("rs") => {}
            Some("rt") => return Err(format!("{}: .rt file in input", src.display())),
            _ => continue,
        }
        let dst = output.join(module_path(src.strip_prefix(base).unwrap()));
        let text = at(&src, fs::read_to_string(&src))?;
        let rt = rs2rt::convert(&text).map_err(|err| format!("{}:{err}", src.display()))?;
        if generated.insert(dst.clone(), rt).is_some() {
            return Err(format!("{}: conflicting module paths", dst.display()));
        }
    }
    if generated.is_empty() {
        return Err(format!("{}: no .rs files", input.display()));
    }
    if at(&output, output.try_exists())? {
        for path in files(&output)? {
            if !generated.contains_key(&path) {
                return Err(format!(
                    "{}: unexpected file in output directory",
                    path.display()
                ));
            }
        }
    }
    for (path, text) in generated {
        if check {
            if at(&path, fs::read(&path))? != text.as_bytes() {
                return Err(format!("{}: generated file is stale", path.display()));
            }
        } else {
            replace(&path, &text)?;
        }
    }
    Ok(())
}

// Replace the directory entry rather than truncating a possible hard link.
fn replace(path: &Path, text: &str) -> Result<(), String> {
    let dir = path.parent().unwrap();
    at(dir, fs::create_dir_all(dir))?;
    let tmp = dir.join(format!(".rs2rt-{}.tmp", std::process::id()));
    let mut file = at(&tmp, fs::File::create_new(&tmp))?;
    let result = file
        .write_all(text.as_bytes())
        .and_then(|_| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    at(path, result)
}
