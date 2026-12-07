use clap::{ArgGroup, Parser, ValueEnum};
use std::io::{self, Write};
use std::process::ExitCode;

#[derive(Clone, Copy, ValueEnum)]
enum Style {
    Windows,
    Posix,
}

#[derive(Clone, Copy)]
enum Selector {
    Parent,
    Leaf,
    Stem,
    Extension,
    Root,
}

#[derive(Parser)]
#[command(
    name = "splitpath",
    version,
    about = "Extract parts of literal paths without accessing the filesystem"
)]
#[command(group(ArgGroup::new("selector").args(["parent", "leaf", "stem", "extension", "root"]).multiple(false)))]
struct Args {
    #[arg(
        long,
        value_enum,
        required = true,
        help = "Path syntax to use on every platform"
    )]
    style: Style,

    #[arg(long, help = "Print the parent path")]
    parent: bool,

    #[arg(long, help = "Print the final name (the default)")]
    leaf: bool,

    #[arg(long, help = "Print the final name without its extension")]
    stem: bool,

    #[arg(
        long,
        help = "Print the extension, including its dot; names beginning with a dot have no extension"
    )]
    extension: bool,

    #[arg(long, help = "Print the root or drive prefix")]
    root: bool,

    #[arg(
        required = true,
        num_args = 1..,
        value_name = "PATH",
        help = "Literal paths; use -- before paths beginning with a hyphen"
    )]
    paths: Vec<String>,
}

impl Args {
    fn selector(&self) -> Selector {
        if self.parent {
            Selector::Parent
        } else if self.stem {
            Selector::Stem
        } else if self.extension {
            Selector::Extension
        } else if self.root {
            Selector::Root
        } else {
            Selector::Leaf
        }
    }
}

fn is_separator(byte: u8, style: Style) -> bool {
    byte == b'/' || matches!(style, Style::Windows) && byte == b'\\'
}

fn skip_separators(bytes: &[u8], mut index: usize, style: Style) -> usize {
    while index < bytes.len() && is_separator(bytes[index], style) {
        index += 1;
    }
    index
}

fn root_end(path: &str, style: Style) -> Result<usize, &'static str> {
    let bytes = path.as_bytes();
    if matches!(style, Style::Posix) {
        return Ok(skip_separators(bytes, 0, style));
    }
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Ok(skip_separators(bytes, 2, style));
    }
    if bytes.len() >= 2 && is_separator(bytes[0], style) && is_separator(bytes[1], style) {
        let server_start = 2;
        let mut server_end = server_start;
        while server_end < bytes.len() && !is_separator(bytes[server_end], style) {
            server_end += 1;
        }
        if server_end == server_start || server_end == bytes.len() {
            return Err("a UNC path requires a server and share name");
        }
        let share_start = skip_separators(bytes, server_end, style);
        let mut share_end = share_start;
        while share_end < bytes.len() && !is_separator(bytes[share_end], style) {
            share_end += 1;
        }
        if share_end == share_start {
            return Err("a UNC path requires a server and share name");
        }
        return Ok(skip_separators(bytes, share_end, style));
    }
    Ok(skip_separators(bytes, 0, style))
}

fn extract(path: &str, style: Style, selector: Selector) -> Result<&str, &'static str> {
    if path.is_empty() {
        return Err("the path is empty");
    }
    if path.contains('\0') {
        return Err("the path contains a NUL character");
    }
    let root = root_end(path, style)?;
    if matches!(selector, Selector::Root) {
        return Ok(&path[..root]);
    }
    let bytes = path.as_bytes();
    let mut end = bytes.len();
    while end > root && is_separator(bytes[end - 1], style) {
        end -= 1;
    }
    if end == root {
        return Ok("");
    }
    let start = bytes[root..end]
        .iter()
        .rposition(|&byte| is_separator(byte, style))
        .map_or(root, |index| root + index + 1);
    if matches!(selector, Selector::Parent) {
        let mut parent_end = start;
        while parent_end > root && is_separator(bytes[parent_end - 1], style) {
            parent_end -= 1;
        }
        return Ok(&path[..parent_end]);
    }
    let leaf = &path[start..end];
    let extension_start = if leaf.starts_with('.') {
        None
    } else {
        leaf.rfind('.')
    };
    Ok(match selector {
        Selector::Leaf => leaf,
        Selector::Stem => extension_start.map_or(leaf, |index| &leaf[..index]),
        Selector::Extension => extension_start.map_or("", |index| &leaf[index..]),
        Selector::Parent | Selector::Root => unreachable!(),
    })
}

fn run(args: &Args) -> Result<(), String> {
    let selector = args.selector();
    let results = args
        .paths
        .iter()
        .map(|path| {
            extract(path, args.style, selector)
                .map_err(|error| format!("invalid path {path:?}: {error}"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let stdout = io::stdout();
    let mut output = stdout.lock();
    for result in results {
        if let Err(error) = writeln!(output, "{result}") {
            if error.kind() == io::ErrorKind::BrokenPipe {
                return Ok(());
            }
            return Err(format!("could not write output: {error}"));
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let args = Args::parse();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("splitpath: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_names_and_drive_roots() {
        let path = "C:\\reports/annual.csv\\";
        assert_eq!(
            extract(path, Style::Windows, Selector::Leaf),
            Ok("annual.csv")
        );
        assert_eq!(extract(path, Style::Windows, Selector::Stem), Ok("annual"));
        assert_eq!(
            extract(path, Style::Windows, Selector::Extension),
            Ok(".csv")
        );
        assert_eq!(
            extract(path, Style::Windows, Selector::Parent),
            Ok("C:\\reports")
        );
        assert_eq!(extract(path, Style::Windows, Selector::Root), Ok("C:\\"));
        assert_eq!(
            extract("C:report", Style::Windows, Selector::Parent),
            Ok("C:")
        );
        assert_eq!(extract("C:\\", Style::Windows, Selector::Leaf), Ok(""));
        assert_eq!(extract("C:\\", Style::Windows, Selector::Parent), Ok(""));
    }

    #[test]
    fn unc_shares_are_roots() {
        let path = "\\\\server\\share\\folder\\file.txt";
        assert_eq!(
            extract(path, Style::Windows, Selector::Root),
            Ok("\\\\server\\share\\")
        );
        assert_eq!(
            extract("//server/share/item", Style::Windows, Selector::Parent),
            Ok("//server/share/")
        );
        assert_eq!(
            extract("//server/share", Style::Windows, Selector::Leaf),
            Ok("")
        );
        assert!(extract("\\\\server", Style::Windows, Selector::Root).is_err());
        assert!(extract("\\\\server\\", Style::Windows, Selector::Leaf).is_err());
    }

    #[test]
    fn posix_paths_preserve_spelling_and_dot_segments() {
        let path = "/Mixed//../résumé.tar.gz///";
        assert_eq!(
            extract(path, Style::Posix, Selector::Parent),
            Ok("/Mixed//..")
        );
        assert_eq!(
            extract(path, Style::Posix, Selector::Stem),
            Ok("résumé.tar")
        );
        assert_eq!(extract(path, Style::Posix, Selector::Extension), Ok(".gz"));
        assert_eq!(extract("/", Style::Posix, Selector::Leaf), Ok(""));
        assert_eq!(extract("/item", Style::Posix, Selector::Parent), Ok("/"));
        assert_eq!(extract("a\\b", Style::Posix, Selector::Leaf), Ok("a\\b"));
        assert_eq!(extract("..", Style::Posix, Selector::Stem), Ok(".."));
    }

    #[test]
    fn leading_dot_names_have_no_extension() {
        for path in [".profile", ".config.json", ".", ".."] {
            assert_eq!(extract(path, Style::Posix, Selector::Stem), Ok(path));
            assert_eq!(extract(path, Style::Posix, Selector::Extension), Ok(""));
        }
        assert_eq!(extract("name.", Style::Posix, Selector::Extension), Ok("."));
        assert!(extract("", Style::Posix, Selector::Leaf).is_err());
        assert!(extract("a\0b", Style::Windows, Selector::Leaf).is_err());
    }

    #[test]
    fn parser_requires_style_and_exclusive_selectors() {
        assert!(
            Args::try_parse_from([
                "splitpath",
                "--style",
                "windows",
                "--leaf",
                "C:\\reports\\annual.csv"
            ])
            .is_ok()
        );
        assert!(
            Args::try_parse_from([
                "splitpath",
                "--style",
                "windows",
                "--leaf",
                "--parent",
                "C:\\reports\\annual.csv"
            ])
            .is_err()
        );
        assert!(Args::try_parse_from(["splitpath", "file.txt"]).is_err());
        assert!(Args::try_parse_from(["splitpath", "--style", "posix"]).is_err());
    }
}
