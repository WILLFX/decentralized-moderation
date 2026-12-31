use flate2::bufread::GzDecoder;
use serde::{
    de::{DeserializeOwned, IgnoredAny},
    Deserialize, Serialize,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, BufWriter, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const SETTLED: &str = "settled-moderation.json";
const KIND: &str = "local-moderation-checkpoint";
const MAX_STATE: usize = 512 * 1024 * 1024;
const MAX_FILE: u64 = 513 * 1024 * 1024;
const MAX_EXPANDED_STATE: u64 = 1024 * 1024 * 1024;
fn require(ok: bool, code: &'static str) -> Result<()> {
    ok.then_some(()).ok_or_else(|| code.into())
}
#[derive(Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
struct Snapshot {
    kind: String,
    source_run: String,
    deployment: Value,
    fingerprint: Value,
    state: String,
    state_sha256: String,
    created_at: Value,
    version: Value,
    endpoint: Value,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Config {
    pub run: Option<PathBuf>,
    pub deployment: Option<Value>,
    pub input: Option<PathBuf>,
    pub target: Option<PathBuf>,
    pub raw_target: Option<PathBuf>,
    pub fingerprint: Option<Value>,
    pub state_sha256: Option<String>,
    pub created_at: Option<String>,
    pub version: Option<String>,
    pub endpoint: Option<String>,
}
impl Config {
    fn run(&self) -> Result<&Path> {
        self.run.as_deref().ok_or("RUN_REQUIRED".into())
    }
    fn deployment(&self) -> Result<&Value> {
        self.deployment.as_ref().ok_or("DEPLOYMENT_REQUIRED".into())
    }
}
fn read_file<T>(path: &Path, max: u64, read: impl FnOnce(&mut dyn Read) -> Result<T>) -> Result<T> {
    require(fs::symlink_metadata(path)?.is_file(), "UNSAFE_FILE")?;
    let file = File::open(path)?;
    let before = file.metadata()?;
    require(
        before.is_file() && (1..=max).contains(&before.len()),
        "CHECKPOINT_FILE_SIZE_LIMIT",
    )?;
    let mut bounded = file.take(before.len() + 1);
    let result = read(&mut bounded)?;
    require(bounded.limit() == 1, "INPUT_CHANGED")?;
    for after in [bounded.get_ref().metadata()?, fs::symlink_metadata(path)?] {
        require(
            after.is_file()
                && before.len() == after.len()
                && before.modified()? == after.modified()?,
            "INPUT_CHANGED",
        )?;
    }
    Ok(result)
}
fn parse<T: DeserializeOwned>(r: &mut dyn Read) -> Result<T> {
    Ok(serde_json::from_reader(BufReader::with_capacity(65536, r))?)
}
fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
    read_file(path, MAX_FILE, parse)
}
fn amount(v: &Value) -> Result<u64> {
    if let Some(n) = v.as_u64() {
        return Ok(n);
    }
    let s = v.as_str().ok_or("INVALID_BLOCK_QUANTITY")?;
    match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        Some(hex) => Ok(u64::from_str_radix(hex, 16)?),
        None => Ok(s.parse()?),
    }
}
fn portable(path: &str) -> String {
    let s = path.replace('\\', "/");
    let b = s.as_bytes();
    if b.len() >= 3 && b[0].is_ascii_alphabetic() && &b[1..3] == b":/" {
        format!("/mnt/{}/{}", (b[0] as char).to_ascii_lowercase(), &s[3..])
    } else {
        s
    }
}
fn hash(state: &str) -> String {
    hex::encode(Sha256::digest(state))
}
struct HexReader<'a>(&'a [u8]);
impl Read for HexReader<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let count = out.len().min(self.0.len() / 2);
        let (chunk, rest) = self.0.split_at(count * 2);
        hex::decode_to_slice(chunk, &mut out[..count]).map_err(io::Error::other)?;
        self.0 = rest;
        Ok(count)
    }
}
fn decoded(state: &str) -> GzDecoder<BufReader<HexReader<'_>>> {
    GzDecoder::new(BufReader::new(HexReader(&state.as_bytes()[2..])))
}
// Require non-null histories without materializing their contents.
#[derive(Deserialize)]
struct History {
    accounts: Option<IgnoredAny>,
    blocks: Option<IgnoredAny>,
    transactions: Option<IgnoredAny>,
    block: Block,
}
#[derive(Deserialize, Serialize)]
struct Block {
    number: Value,
    timestamp: Value,
}
fn state_header(state: &str) -> Result<Block> {
    require(
        (4..=MAX_STATE).contains(&state.len()) && state.len() % 2 == 0,
        "CHECKPOINT_STATE_LENGTH",
    )?;
    require(
        matches!(state.as_bytes(), [b'0', b'x' | b'X', ..]),
        "CHECKPOINT_STATE_HEX",
    )?;
    let mut gzip = decoded(state);
    let header = history_header(&mut gzip)?;
    // CRC and length passed at EOF. Require exactly one gzip member.
    let hex = gzip.into_inner();
    require(
        hex.buffer().is_empty() && hex.get_ref().0.is_empty(),
        "TRAILING_COMPRESSED_DATA",
    )?;
    Ok(header)
}
fn history_header(reader: impl Read) -> Result<Block> {
    // Distinguish real EOF from the size limit.
    let mut bounded = reader.take(MAX_EXPANDED_STATE + 1);
    let h: History = parse(&mut bounded)?;
    require(bounded.limit() != 0, "STATE_EXPANDED_SIZE_LIMIT")?;
    require(
        h.accounts.is_some() && h.blocks.is_some() && h.transactions.is_some(),
        "CHECKPOINT_HISTORY_REQUIRED",
    )?;
    amount(&h.block.number)?;
    amount(&h.block.timestamp)?;
    Ok(h.block)
}
fn head(fingerprint: &Value) -> Result<(u64, &str)> {
    let h = &fingerprint["head"];
    let hash = h["hash"].as_str().ok_or("HEAD_HASH_REQUIRED")?;
    require(
        hash.len() == 66
            && hash.starts_with("0x")
            && hash[2..].bytes().all(|b| b.is_ascii_hexdigit()),
        "INVALID_HEAD_HASH",
    )?;
    Ok((amount(&h["number"])?, hash))
}
fn metadata(s: &Snapshot) -> Value {
    json!({"kind":s.kind,"sourceRun":s.source_run,"deployment":s.deployment,"fingerprint":s.fingerprint,
        "stateSha256":s.state_sha256,"createdAt":s.created_at,"version":s.version,"endpoint":s.endpoint})
}
fn verify(s: &Snapshot, c: &Config) -> Result<Block> {
    require(s.kind == KIND, "CHECKPOINT_KIND_MISMATCH")?;
    require(
        &s.deployment == c.deployment()?,
        "CHECKPOINT_DEPLOYMENT_MISMATCH",
    )?;
    require(
        portable(&s.source_run) == portable(&c.run()?.to_string_lossy()),
        "CHECKPOINT_SOURCE_RUN_MISMATCH",
    )?;
    require(
        hash(&s.state) == s.state_sha256,
        "CHECKPOINT_STATE_HASH_MISMATCH",
    )?;
    verify_block(s)
}
fn verify_block(s: &Snapshot) -> Result<Block> {
    let header = state_header(&s.state)?;
    require(
        amount(&header.number)? == head(&s.fingerprint)?.0,
        "CHECKPOINT_EXPORTED_NUMBER_MISMATCH",
    )?;
    require(
        amount(&header.timestamp)? == amount(&s.fingerprint["head"]["timestamp"])?,
        "CHECKPOINT_EXPORTED_TIME_MISMATCH",
    )?;
    Ok(header)
}
fn destination(path: &Path) -> Result<PathBuf> {
    let name = path.file_name().ok_or("INVALID_TARGET")?;
    #[cfg(windows)]
    {
        let s = name.to_string_lossy();
        require(
            !s.contains(':') && !s.ends_with(['.', ' ']),
            "INVALID_TARGET",
        )?;
    }
    let dir = path
        .parent()
        .filter(|p| p.is_dir())
        .ok_or("TARGET_PARENT_REQUIRED")?
        .canonicalize()?;
    Ok(dir.join(name))
}

// On retry, hash the expected bytes without rewriting an existing file.
struct Output {
    max: u64,
    target: PathBuf,
    temp: Option<PathBuf>,
    file: Option<File>,
    hash: Sha256,
    replace: bool,
}
impl Write for Output {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if let Some(file) = &mut self.file {
            file.write_all(bytes)?;
        }
        self.hash.write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.file.as_mut().map_or(Ok(()), Write::flush)
    }
}
impl Drop for Output {
    fn drop(&mut self) {
        drop(self.file.take());
        if let Some(temp) = &self.temp {
            let _ = fs::remove_file(temp);
        }
    }
}
impl Output {
    fn stage(
        target: PathBuf,
        replace: bool,
        max: u64,
        write: impl FnOnce(&mut dyn Write) -> Result<()>,
    ) -> Result<Self> {
        let exists = match fs::symlink_metadata(&target) {
            Ok(m) if m.is_file() => true,
            Ok(_) => return Err("UNSAFE_TARGET".into()),
            Err(e) if e.kind() == ErrorKind::NotFound => false,
            Err(e) => return Err(e.into()),
        };
        let mut out = Self {
            target,
            replace,
            max,
            file: None,
            temp: None,
            hash: Sha256::new(),
        };
        if replace || !exists {
            let id = std::process::id();
            let temp = out.target.with_added_extension(format!("{id}.tmp"));
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            out.file = Some(options.open(&temp)?);
            out.temp = Some(temp);
        }
        let mut writer = BufWriter::with_capacity(65536, &mut out);
        write(&mut writer)?;
        writer.flush()?;
        drop(writer);
        if let Some(file) = out.file.take() {
            file.sync_all()?;
        }
        Ok(out)
    }
    fn check(&self) -> Result<()> {
        let path = self.temp.as_ref().unwrap_or(&self.target);
        read_file(path, self.max, |r| {
            let mut digest = Sha256::new();
            io::copy(r, &mut digest)?;
            require(
                digest.finalize() == self.hash.clone().finalize(),
                "CHECKPOINT_WRITE_READBACK_MISMATCH",
            )
        })
    }
    fn publish(mut self) -> Result<()> {
        if let Some(temp) = &self.temp {
            if self.replace {
                fs::rename(temp, &self.target)?;
            } else {
                install(temp, &self.target)?;
            }
            self.temp = None;
        }
        #[cfg(unix)]
        if let Err(e) = File::open(self.target.parent().unwrap())?.sync_all() {
            // DrvFS can reject directory fsync.
            if !matches!(e.kind(), ErrorKind::InvalidInput | ErrorKind::Unsupported) {
                return Err(e.into());
            }
        }
        Ok(())
    }
}
// Both OS paths fail if another writer got there first.
#[cfg(not(windows))]
fn install(temp: &Path, target: &Path) -> io::Result<()> {
    fs::hard_link(temp, target)?;
    fs::remove_file(temp)
}
#[cfg(windows)]
fn install(temp: &Path, target: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileW(from: *const u16, to: *const u16) -> i32;
    }
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let (from, to) = (wide(temp), wide(target));
    // SAFETY: Live, NUL-terminated UTF-16 buffers.
    if unsafe { MoveFileW(from.as_ptr(), to.as_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
fn publish<const N: usize>(outputs: [Output; N]) -> Result<()> {
    // Verify every file before publishing any.
    outputs.iter().try_for_each(Output::check)?;
    outputs.into_iter().try_for_each(Output::publish)
}
fn stage_snapshot(target: PathBuf, s: &Snapshot, replace: bool) -> Result<Output> {
    Output::stage(target, replace, MAX_FILE, |w| {
        serde_json::to_writer_pretty(&mut *w, s)?;
        w.write_all(b"\n")?;
        Ok(())
    })
}
#[derive(Deserialize)]
struct RpcDump {
    jsonrpc: String,
    id: Value,
    result: String,
}
fn scan_paths(run: &Path) -> Result<Vec<PathBuf>> {
    let mut dirs = vec![run.join("checkpoints")];
    for entry in fs::read_dir(run)? {
        let entry = entry?;
        if entry.file_type()?.is_dir()
            && entry.file_name().to_string_lossy().starts_with("recovery-")
        {
            dirs.push(entry.path().join("checkpoints"));
        }
    }
    let mut paths = Vec::new();
    for dir in dirs {
        if !dir.try_exists()? {
            continue;
        }
        require(
            fs::symlink_metadata(&dir)?.is_dir(),
            "SYMLINK_CHECKPOINT_DIRECTORY",
        )?;
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name == "current-moderation.json"
                || name == SETTLED
                || name.starts_with("moderation-")
                    && name.ends_with(".json")
                    && !name.ends_with("-verification.json")
            {
                paths.push(entry.path());
            }
        }
    }
    paths.sort();
    Ok(paths)
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct ScanSnapshot {
    kind: String,
    fingerprint: Value,
}
fn select(c: &Config) -> Result<Value> {
    let mut selected = None;
    let mut divergent = false;
    for path in scan_paths(c.run()?)? {
        let s: ScanSnapshot = read_json(&path)?;
        if s.kind != KIND {
            continue;
        }
        let (number, hash) = head(&s.fingerprint)?;
        if let Some((_, n, previous)) = &selected {
            if number < *n {
                continue;
            }
            if number == *n {
                divergent |= hash != previous;
                if !path.ends_with(SETTLED) {
                    continue;
                }
            } else {
                divergent = false;
            }
        }
        selected = Some((path, number, hash.to_owned()));
    }
    require(
        !divergent,
        "DIVERGENT_CHECKPOINTS_REQUIRE_EXPLICIT_SELECTION",
    )?;
    let (path, number, hash) = selected.ok_or("NO_SAVED_CHECKPOINT")?;
    let s: Snapshot = read_json(&path)?;
    require(
        head(&s.fingerprint)? == (number, hash.as_str()),
        "CHECKPOINT_CHANGED_DURING_SELECTION",
    )?;
    verify(&s, c)?;
    Ok(
        json!({"snapshotPath":path,"number":number.to_string(),"headHash":hash,"snapshot":metadata(&s),"engine":"native-rust"}),
    )
}
pub fn execute(command: &str, c: &Config) -> Result<Value> {
    let input = c.input.as_deref().ok_or("INPUT_REQUIRED");
    let target = c.target.as_deref().ok_or("TARGET_REQUIRED");
    match command {
        "limits" => Ok(
            json!({"maxStateHexBytes":MAX_STATE,"maxFileBytes":MAX_FILE,"maxExpandedBytes":MAX_EXPANDED_STATE}),
        ),
        "select" => select(c),
        "verify" | "restore" => {
            let s: Snapshot = read_json(input?)?;
            let block = verify(&s, c)?;
            if command == "verify" {
                return Ok(metadata(&s));
            }
            let raw = destination(c.raw_target.as_deref().ok_or("RAW_TARGET_REQUIRED")?)?;
            let snapshot = destination(target?)?;
            #[cfg(windows)]
            let same =
                raw.to_string_lossy().to_lowercase() == snapshot.to_string_lossy().to_lowercase();
            #[cfg(not(windows))]
            let same = raw == snapshot;
            require(!same, "SAME_RESTORE_TARGET")?;
            let snapshot = stage_snapshot(snapshot, &s, false)?;
            let state = Output::stage(raw, false, MAX_EXPANDED_STATE, |w| {
                io::copy(&mut decoded(&s.state), w)?;
                Ok(())
            })?;
            publish([state, snapshot])?;
            Ok(json!({"snapshot":metadata(&s),"rawHead":block,"engine":"native-rust"}))
        }
        "header" => Ok(json!(read_file(input?, MAX_EXPANDED_STATE, |r| {
            history_header(r)
        })?)),
        "inspect-export" | "pack" => {
            let rpc: RpcDump = read_json(input?)?;
            require(
                rpc.jsonrpc == "2.0" && rpc.id == json!(1),
                "DUMP_RPC_CONTEXT",
            )?;
            let state = rpc.result;
            let state_sha256 = hash(&state);
            if command == "inspect-export" {
                let block = state_header(&state)?;
                return Ok(
                    json!({"block":block,"stateSha256":state_sha256,"engine":"native-rust"}),
                );
            }
            require(
                Some(&state_sha256) == c.state_sha256.as_ref(),
                "EXPORT_CHANGED_BEFORE_PACK",
            )?;
            let s = Snapshot {
                kind: KIND.into(),
                source_run: c.run()?.to_string_lossy().into(),
                deployment: c.deployment()?.clone(),
                fingerprint: c.fingerprint.clone().ok_or("FINGERPRINT_REQUIRED")?,
                state,
                state_sha256,
                created_at: json!(c.created_at),
                version: json!(c.version),
                endpoint: json!(c.endpoint),
            };
            verify_block(&s)?;
            publish([stage_snapshot(destination(target?)?, &s, true)?])?;
            Ok(
                json!({"head":s.fingerprint["head"],"savedAt":s.created_at,"checkpoint":target?,"engine":"native-rust"}),
            )
        }
        _ => Err("UNKNOWN_CHECKPOINT_COMMAND".into()),
    }
}
pub fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args == ["version"] {
        println!("swarm-checkpoint/1");
        return Ok(());
    }
    require(args.len() == 2, "CHECKPOINT_ARGUMENTS_REQUIRED")?;
    require(args[1].len() <= 64 * 1024, "CONFIG_SIZE_LIMIT")?;
    let mut result = execute(&args[0], &serde_json::from_str(&args[1])?)?;
    result["engine"] = json!("native-rust");
    let peak = fs::read_to_string("/proc/self/status").ok().and_then(|s| {
        let rss = s.lines().find_map(|line| line.strip_prefix("VmHWM:"))?;
        rss.split_whitespace().next()?.parse::<u64>().ok()
    });
    result["selectionPeakRssKiB"] = json!(peak);
    println!("{result}");
    Ok(())
}
