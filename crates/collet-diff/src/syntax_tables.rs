//! Static `.rodata` lexical language specification tables (25 languages) for
//! `collet-diff::syntax` (RFC-0003 §2.5, D-SEAM-1).
//!
//! `0.00 ms` cold-start initialization, zero relocation fat-pointer overhead,
//! `#![forbid(unsafe_code)]`, `effects = []`.

/// Compact 1-byte language identifier indexing [`LANG_SPECS`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct LangId(u8);

impl LangId {
    pub const PLAIN: Self = Self(0);
    pub const RUST: Self = Self(1);
    pub const LEAN: Self = Self(2);
    pub const C: Self = Self(3);
    pub const CPP: Self = Self(4);
    pub const ZIG: Self = Self(5);
    pub const GO: Self = Self(6);
    pub const PYTHON: Self = Self(7);
    pub const JAVASCRIPT: Self = Self(8);
    pub const TYPESCRIPT: Self = Self(9);
    pub const SHELL: Self = Self(10);
    pub const TOML: Self = Self(11);
    pub const JSON: Self = Self(12);
    pub const YAML: Self = Self(13);
    pub const MARKDOWN: Self = Self(14);
    pub const DOCKERFILE: Self = Self(15);
    pub const SQL: Self = Self(16);
    pub const NIX: Self = Self(17);
    pub const MAKEFILE: Self = Self(18);
    pub const HTML: Self = Self(19);
    pub const CSS: Self = Self(20);
    pub const DIFF: Self = Self(21);
    pub const JAVA: Self = Self(22);
    pub const RUBY: Self = Self(23);
    pub const LUA: Self = Self(24);

    /// Return the static [`LangSpec`] descriptor for this language.
    #[must_use]
    pub fn spec(self) -> &'static LangSpec {
        LANG_SPECS
            .get(usize::from(self.0))
            .unwrap_or(&LANG_SPECS[0])
    }

    /// Human-readable canonical language name.
    #[must_use]
    pub fn name(self) -> &'static str {
        self.spec().name
    }
}

/// Bitflags for language-specific literal and comment syntax features.
pub const FLAG_NESTED_BLOCK: u8 = 1 << 0;
pub const FLAG_SINGLE_QUOTE: u8 = 1 << 1;
pub const FLAG_BACKTICK: u8 = 1 << 2;
pub const FLAG_RAW_RUST: u8 = 1 << 3;
pub const FLAG_TRIPLE_QUOTE: u8 = 1 << 4;

/// Static `.rodata` lexical descriptor for a single language (7 fields <= 12).
#[derive(Debug, Clone, Copy)]
pub struct LangSpec {
    pub name: &'static str,
    pub line_comment: &'static [u8],
    pub block_open: &'static [u8],
    pub block_close: &'static [u8],
    pub flags: u8,
    pub keywords: &'static str,
    pub types: &'static str,
}

impl LangSpec {
    /// Whether this language enables feature `flag`.
    #[must_use]
    pub const fn has_flag(&self, flag: u8) -> bool {
        (self.flags & flag) != 0
    }

    /// Whether `word` is listed in `self.keywords`.
    #[must_use]
    pub fn is_keyword(&self, word: &str) -> bool {
        !self.keywords.is_empty() && self.keywords.split(' ').any(|k| k == word)
    }

    /// Whether `word` is listed in `self.types`.
    #[must_use]
    pub fn is_type(&self, word: &str) -> bool {
        !self.types.is_empty() && self.types.split(' ').any(|t| t == word)
    }
}

const fn spec(
    name: &'static str,
    line_comment: &'static [u8],
    block_open: &'static [u8],
    block_close: &'static [u8],
    flags: u8,
    keywords: &'static str,
    types: &'static str,
) -> LangSpec {
    LangSpec {
        name,
        line_comment,
        block_open,
        block_close,
        flags,
        keywords,
        types,
    }
}

/// Static `.rodata` table of all 25 built-in languages.
pub static LANG_SPECS: [LangSpec; 25] = [
    spec("text", b"", b"", b"", 0, "", ""),
    spec(
        "rust",
        b"//",
        b"/*",
        b"*/",
        FLAG_NESTED_BLOCK | FLAG_RAW_RUST,
        "as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self static struct super trait true type unsafe use where while",
        "bool char f32 f64 i8 i16 i32 i64 i128 isize str u8 u16 u32 u64 u128 usize Option Result Self String Vec Box Cow Arc Rc BTreeMap BTreeSet HashMap HashSet",
    ),
    spec(
        "lean",
        b"--",
        b"/-",
        b"-/",
        FLAG_NESTED_BLOCK,
        "abbrev axiom by cases class def deriving do else end example extends false for fun generalizing have if import in inductive instance lemma let match mutual namespace noncomputable open partial private protected return section set_option structure termination_by then theorem true unfold universe variable where with",
        "Array Bool ByteArray Char Fin Float IO Int List Name Nat Option Prod Prop Sort String Sum Type UInt8 UInt16 UInt32 UInt64 Unit",
    ),
    spec(
        "c",
        b"//",
        b"/*",
        b"*/",
        FLAG_SINGLE_QUOTE,
        "auto break case const continue default do else enum extern for goto if inline register restrict return sizeof static struct switch typedef union volatile while",
        "bool char double float int int8_t int16_t int32_t int64_t long ptrdiff_t short signed size_t ssize_t uint8_t uint16_t uint32_t uint64_t unsigned void FILE NULL",
    ),
    spec(
        "cpp",
        b"//",
        b"/*",
        b"*/",
        FLAG_SINGLE_QUOTE,
        "alignas alignof auto break case catch class co_await co_return concept const consteval constexpr continue default delete do else enum explicit extern false final for friend if inline mutable namespace new noexcept nullptr operator override private protected public requires return sizeof static struct switch template this throw true try typedef typename union using virtual volatile while",
        "bool char double float int int32_t int64_t long short size_t string string_view uint32_t uint64_t unique_ptr unsigned vector void",
    ),
    spec(
        "zig",
        b"//",
        b"",
        b"",
        FLAG_SINGLE_QUOTE,
        "align and asm async await break catch comptime const continue defer else enum errdefer error export extern false fn for if inline null or orelse packed pub return struct switch test threadlocal true try undefined union unreachable var while",
        "anyerror anyopaque bool c_int f32 f64 i8 i16 i32 i64 isize noreturn type u8 u16 u32 u64 usize void",
    ),
    spec(
        "go",
        b"//",
        b"/*",
        b"*/",
        FLAG_SINGLE_QUOTE | FLAG_BACKTICK,
        "break case chan const continue default defer else fallthrough false for func go goto if import interface map nil package range return select struct switch true type var",
        "any bool byte comparable error float32 float64 int int8 int16 int32 int64 rune string uint uint8 uint16 uint32 uint64 uintptr",
    ),
    spec(
        "python",
        b"#",
        b"",
        b"",
        FLAG_SINGLE_QUOTE | FLAG_TRIPLE_QUOTE,
        "and as assert async await break case class continue def del elif else except False finally for from global if import in is lambda match None nonlocal not or pass raise return True try while with yield",
        "Any bool bytes dict float frozenset int list object Optional Self set str tuple type Union",
    ),
    spec(
        "javascript",
        b"//",
        b"/*",
        b"*/",
        FLAG_SINGLE_QUOTE | FLAG_BACKTICK,
        "async await break case catch class const continue default delete do else export extends false finally for from function if import in instanceof let new null of return static super switch this throw true try typeof undefined var void while yield",
        "Array BigInt Boolean Date Error Map Number Object Promise RegExp Set String Symbol Uint8Array",
    ),
    spec(
        "typescript",
        b"//",
        b"/*",
        b"*/",
        FLAG_SINGLE_QUOTE | FLAG_BACKTICK,
        "abstract as async await break case catch class const continue declare default do else enum export extends false finally for from function if implements import in infer interface is keyof let namespace new null of private protected public readonly return satisfies static super switch this throw true try type typeof undefined var void while yield",
        "any Array bigint boolean Map never number object Partial Promise Record Set string symbol unknown void",
    ),
    spec(
        "shell",
        b"#",
        b"",
        b"",
        FLAG_SINGLE_QUOTE | FLAG_BACKTICK,
        "break case continue declare do done elif else esac eval exec exit export fi for function if in local readonly return set shift source then trap typeset unset until while",
        "true false",
    ),
    spec(
        "toml",
        b"#",
        b"",
        b"",
        FLAG_SINGLE_QUOTE | FLAG_TRIPLE_QUOTE,
        "true false",
        "",
    ),
    spec("json", b"//", b"", b"", 0, "true false null", ""),
    spec(
        "yaml",
        b"#",
        b"",
        b"",
        FLAG_SINGLE_QUOTE,
        "true false null yes no",
        "",
    ),
    spec("markdown", b"", b"<!--", b"-->", FLAG_BACKTICK, "", ""),
    spec(
        "dockerfile",
        b"#",
        b"",
        b"",
        FLAG_SINGLE_QUOTE,
        "ADD ARG AS CMD COPY ENTRYPOINT ENV EXPOSE FROM HEALTHCHECK LABEL MAINTAINER ONBUILD RUN SHELL STOPSIGNAL USER VOLUME WORKDIR",
        "",
    ),
    spec(
        "sql",
        b"--",
        b"/*",
        b"*/",
        FLAG_SINGLE_QUOTE | FLAG_BACKTICK,
        "ALTER AND AS ASC BEGIN BY CASE COMMIT CREATE DELETE DESC DISTINCT DROP ELSE END EXISTS FROM GROUP HAVING IN INDEX INNER INSERT INTO IS JOIN LEFT LIMIT NOT NULL ON OR ORDER OUTER PRIMARY REFERENCES ROLLBACK SELECT SET TABLE THEN UNION UNIQUE UPDATE VALUES WHEN WHERE WITH select from where insert update delete create table index join order group by limit and or not null as on in",
        "BIGINT BLOB BOOLEAN CHAR DATE INT INTEGER JSON JSONB NUMERIC REAL TEXT TIMESTAMP UUID VARCHAR",
    ),
    spec(
        "nix",
        b"#",
        b"/*",
        b"*/",
        0,
        "assert builtins else false if import in inherit let null or rec then true with",
        "pkgs lib stdenv",
    ),
    spec(
        "makefile",
        b"#",
        b"",
        b"",
        FLAG_SINGLE_QUOTE,
        "define else endef endif export ifdef ifeq ifndef ifneq include override unexport vpath",
        ".PHONY .DEFAULT .SUFFIXES",
    ),
    spec(
        "html",
        b"",
        b"<!--",
        b"-->",
        FLAG_SINGLE_QUOTE,
        "DOCTYPE html head body script style div span section",
        "",
    ),
    spec(
        "css",
        b"//",
        b"/*",
        b"*/",
        FLAG_SINGLE_QUOTE,
        "important none auto inherit initial unset flex grid block inline relative absolute",
        "",
    ),
    spec(
        "diff",
        b"",
        b"",
        b"",
        0,
        "diff index rename copy similarity Binary",
        "",
    ),
    spec(
        "java",
        b"//",
        b"/*",
        b"*/",
        FLAG_SINGLE_QUOTE | FLAG_TRIPLE_QUOTE,
        "abstract break case catch class continue default do else enum extends false final finally for if implements import instanceof interface new null package private protected public record return sealed static super switch this throw throws true try var void while",
        "boolean byte char double float int long short String Object List Map Set Optional",
    ),
    spec(
        "ruby",
        b"#",
        b"",
        b"",
        FLAG_SINGLE_QUOTE | FLAG_BACKTICK,
        "alias and begin break case class def do else elsif end ensure false for if in module next nil not or redo rescue retry return self super then true undef unless until when while yield",
        "Array Hash Integer String Symbol Object Module Class",
    ),
    spec(
        "lua",
        b"--",
        b"--[[",
        b"]]",
        FLAG_SINGLE_QUOTE,
        "and break do else elseif end false for function goto if in local nil not or repeat return then true until while",
        "table string math io os coroutine",
    ),
];

fn detect_by_filename(base: &str) -> Option<LangId> {
    match base {
        "Dockerfile" | "Containerfile" => Some(LangId::DOCKERFILE),
        "Makefile" | "GNUmakefile" | "makefile" => Some(LangId::MAKEFILE),
        "Cargo.lock" => Some(LangId::TOML),
        "Gemfile" | "Rakefile" => Some(LangId::RUBY),
        "PKGBUILD" | ".bashrc" | ".zshrc" | ".profile" => Some(LangId::SHELL),
        _ => None,
    }
}

fn detect_by_extension(ext: &str) -> Option<LangId> {
    match ext {
        "rs" => Some(LangId::RUST),
        "lean" => Some(LangId::LEAN),
        "c" | "h" => Some(LangId::C),
        "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" => Some(LangId::CPP),
        "zig" => Some(LangId::ZIG),
        "go" => Some(LangId::GO),
        "py" | "pyi" => Some(LangId::PYTHON),
        "js" | "mjs" | "cjs" | "jsx" => Some(LangId::JAVASCRIPT),
        "ts" | "mts" | "cts" | "tsx" => Some(LangId::TYPESCRIPT),
        "sh" | "bash" | "zsh" | "ksh" => Some(LangId::SHELL),
        "toml" => Some(LangId::TOML),
        "json" | "jsonl" | "jsonc" => Some(LangId::JSON),
        "yaml" | "yml" => Some(LangId::YAML),
        "md" | "markdown" | "mdx" => Some(LangId::MARKDOWN),
        "dockerfile" | "containerfile" => Some(LangId::DOCKERFILE),
        "sql" => Some(LangId::SQL),
        "nix" => Some(LangId::NIX),
        "mk" => Some(LangId::MAKEFILE),
        "html" | "htm" | "xml" | "svg" => Some(LangId::HTML),
        "css" | "scss" => Some(LangId::CSS),
        "diff" | "patch" => Some(LangId::DIFF),
        "java" => Some(LangId::JAVA),
        "rb" => Some(LangId::RUBY),
        "lua" => Some(LangId::LUA),
        _ => None,
    }
}

fn detect_by_shebang(first_line: &[u8]) -> Option<LangId> {
    let rest = first_line.strip_prefix(b"#!")?;
    let text = core::str::from_utf8(rest).ok()?;
    let lower = text.to_ascii_lowercase();
    if lower.contains("python") {
        Some(LangId::PYTHON)
    } else if lower.contains("bash")
        || lower.contains("/sh")
        || lower.contains(" sh")
        || lower.contains("zsh")
    {
        Some(LangId::SHELL)
    } else if lower.contains("node") || lower.contains("deno") || lower.contains("bun") {
        Some(LangId::JAVASCRIPT)
    } else if lower.contains("ruby") {
        Some(LangId::RUBY)
    } else if lower.contains("lua") {
        Some(LangId::LUA)
    } else {
        None
    }
}

/// Detect language by exact filename, lowercase extension, or `#!` shebang.
#[must_use]
pub fn detect_language(path: Option<&str>, first_line: Option<&[u8]>) -> LangId {
    if let Some(p) = path {
        let base = p.rsplit('/').next().unwrap_or(p);
        if let Some(lang) = detect_by_filename(base) {
            return lang;
        }
        if let Some((_, ext_raw)) = base.rsplit_once('.') {
            let ext = ext_raw.to_ascii_lowercase();
            if let Some(lang) = detect_by_extension(&ext) {
                return lang;
            }
        }
    }
    if let Some(line) = first_line
        && let Some(lang) = detect_by_shebang(line)
    {
        return lang;
    }
    LangId::PLAIN
}
