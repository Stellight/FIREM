use super::*;
use flate2::{read::ZlibDecoder, write::ZlibEncoder, Compression};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{Read, Write},
};

const CHUNK: usize = 1024 * 1024;
const PRIVATE: Fault = (
    -32203,
    "目录含凭据文件、密钥或版本库，已停止快照，请先移出敏感文件",
);
pub(super) const BROKEN: Fault = (-32204, "快照不完整、内容损坏或路径无效，未通过完整性检查");

#[derive(Serialize, Deserialize, PartialEq)]
pub(super) struct Entry {
    pub hash: String,
    pub size: u64,
    chunks: Vec<String>,
}
#[derive(Serialize, Deserialize)]
pub(super) struct Image {
    pub present: bool,
    pub files: BTreeMap<String, Entry>,
    pub config: BTreeMap<String, String>,
    pub runtime: Value,
    pub packages: BTreeMap<String, String>,
}

pub(super) fn attach(db: &Connection) -> Result<()> {
    if db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_database_list WHERE name='vault')",
            [],
            |r| r.get::<_, bool>(0),
        )
        .map_err(|_| STORAGE)?
    {
        return Ok(());
    }
    let path = Path::new(db.path().ok_or(STORAGE)?).with_file_name("snapshots.sqlite");
    files::metadata(&path)?;
    db.execute(
        "ATTACH DATABASE ?1 AS vault",
        [path.to_str().ok_or(STORAGE)?],
    )
    .map_err(|_| STORAGE)?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS vault.chunks(hash TEXT PRIMARY KEY, body BLOB NOT NULL) WITHOUT ROWID;").map_err(|_|STORAGE)
}

fn valid(name: &str) -> bool {
    !name.is_empty()
        && !name.contains(['/', '\\', ':', '\0'])
        && !name.ends_with(['.', ' '])
        && name != ".."
        && name != "."
}
fn check_name(name: &str) -> Result<()> {
    if !valid(name) {
        return Err(BROKEN);
    }
    let lower = name.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        ".git"
            | ".ssh"
            | ".aws"
            | ".npmrc"
            | ".pypirc"
            | ".netrc"
            | "_netrc"
            | "id_rsa"
            | "id_ed25519"
            | ".env"
            | "credentials.json"
            | "pip.ini"
            | "pip.conf"
    ) || lower.starts_with(".env.")
        || [".pfx", ".p12", ".key"]
            .iter()
            .any(|ext| lower.ends_with(ext))
    {
        return Err(PRIVATE);
    }
    Ok(())
}
pub(super) fn marker(path: &str) -> bool {
    path.split_once('/').is_some_and(|(a, b)| {
        a.eq_ignore_ascii_case("lib")
            && [
                ".firem-restore-",
                ".firem-replaced-",
                ".firem-failed-",
                ".firem-stage-",
            ]
            .iter()
            .any(|prefix| {
                b.strip_prefix(prefix)
                    .is_some_and(|s| Uuid::parse_str(s).is_ok())
            })
    })
}

fn block(db: &Connection, key: &str) -> Result<Vec<u8>> {
    let body: Vec<u8> = db
        .query_row("SELECT body FROM vault.chunks WHERE hash=?1", [key], |r| {
            r.get(0)
        })
        .map_err(|_| BROKEN)?;
    let mut data = vec![];
    ZlibDecoder::new(&body[..])
        .take(CHUNK as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|_| BROKEN)?;
    if data.len() > CHUNK || format!("{:x}", Sha256::digest(&data)) != key {
        return Err(BROKEN);
    }
    Ok(data)
}

fn file_entry(path: &Path, db: Option<&Connection>, buf: &mut [u8]) -> Result<Entry> {
    let mut input = File::open(path).map_err(|_| IO)?;
    let mut digest = Sha256::new();
    let mut size = 0;
    let mut chunks = vec![];
    loop {
        let mut n = 0;
        while n < buf.len() {
            let read = input.read(&mut buf[n..]).map_err(|_| IO)?;
            if read == 0 {
                break;
            }
            n += read;
        }
        if n == 0 {
            break;
        }
        let bytes = &buf[..n];
        if size == 0
            && bytes.starts_with(b"-----BEGIN ")
            && String::from_utf8_lossy(&bytes[..n.min(100)]).contains("PRIVATE KEY")
        {
            return Err(PRIVATE);
        }
        size += n as u64;
        digest.update(bytes);
        let key = format!("{:x}", Sha256::digest(bytes));
        if let Some(conn) = db {
            let exists = conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM vault.chunks WHERE hash=?1)",
                    [&key],
                    |r| r.get::<_, bool>(0),
                )
                .map_err(|_| STORAGE)?;
            if !exists {
                let mut z = ZlibEncoder::new(Vec::new(), Compression::fast());
                z.write_all(bytes).map_err(|_| IO)?;
                conn.execute(
                    "INSERT INTO vault.chunks VALUES(?1,?2)",
                    params![key, z.finish().map_err(|_| IO)?],
                )
                .map_err(|_| STORAGE)?;
            } else if block(conn, &key)? != bytes {
                return Err(BROKEN);
            }
        }
        chunks.push(key);
    }
    Ok(Entry {
        hash: format!("{:x}", digest.finalize()),
        size,
        chunks,
    })
}

fn collect(base: &Path, db: Option<&Connection>, py: bool) -> Result<BTreeMap<String, Entry>> {
    let mut files = BTreeMap::new();
    let mut stack = vec![(base.to_owned(), String::new())];
    let mut buffer = vec![0; CHUNK];
    while let Some((path, prefix)) = stack.pop() {
        for item in fs::read_dir(path).map_err(|_| IO)? {
            let item = item.map_err(|_| IO)?;
            let name = item.file_name().into_string().map_err(|_| UNSAFE)?;
            check_name(&name)?;
            let key = format!("{prefix}{name}");
            let entry = files::metadata(&item.path())?.ok_or(STALE)?;
            if py && marker(&key) {
                continue;
            }
            if key.matches('/').count() > 95 {
                return Err(UNSAFE);
            }
            if entry.is_dir() {
                stack.push((item.path(), format!("{key}/")));
                files.insert(
                    key,
                    Entry {
                        hash: String::new(),
                        size: 0,
                        chunks: vec![],
                    },
                );
            } else {
                files.insert(key, file_entry(&item.path(), db, &mut buffer)?);
            }
        }
    }
    Ok(files)
}

pub(super) fn capture(slot: &Slot, db: Option<&Connection>) -> Result<Image> {
    let py = slot.scope != "node_modules";
    let base = &slot.folder;
    files::check_directory(base)?;
    let present = base.is_dir();
    let files = if present {
        collect(base, db, py)?
    } else {
        BTreeMap::new()
    };
    let names: &[&str] = if py {
        &[
            "pyproject.toml",
            "requirements.txt",
            "uv.lock",
            "poetry.lock",
            ".python-version",
        ]
    } else {
        &[
            "package.json",
            "package-lock.json",
            "npm-shrinkwrap.json",
            ".node-version",
            ".nvmrc",
        ]
    };
    let mut config = BTreeMap::new();
    for name in names {
        let path = slot.target.dir.join(name);
        if let Some(meta) = files::metadata(&path)? {
            if !meta.is_file() {
                return Err(UNSAFE);
            }
            config.insert(name.to_string(), files::fingerprint(&path)?);
        }
    }
    let mut packages = BTreeMap::new();
    let mut runtime = Value::Null;
    if present {
        let current = slot.target.inspect()?;
        runtime = json!({"version":current["runtime"]["version"],"executable":current["runtime"]["executable"],"requirement":current["runtime"]["requirement"]});
        for (name, p) in current["packages"].as_object().ok_or(VERIFY)? {
            if let Some(v) = p["installed"].as_str() {
                packages.insert(name.clone(), v.to_string());
            }
        }
    }
    Ok(Image {
        present,
        files,
        config,
        runtime,
        packages,
    })
}

impl Image {
    pub fn encode(&self) -> Result<String> {
        serde_json::to_string(self).map_err(|_| STORAGE)
    }
    pub fn digest(&self) -> Result<String> {
        Ok(format!("{:x}", Sha256::digest(self.encode()?.as_bytes())))
    }
    pub fn summary(&self) -> Value {
        json!({"present":self.present,"fileCount":self.files.values().filter(|f|!f.hash.is_empty()).count(),"bytes":self.files.values().map(|f|f.size).sum::<u64>(),"packageCount":self.packages.len(),"runtime":self.runtime})
    }
    pub fn refs(&self) -> BTreeSet<&str> {
        self.files
            .values()
            .flat_map(|e| e.chunks.iter().map(String::as_str))
            .collect()
    }
    pub fn materialize(&self, db: &Connection, path: &Path) -> Result<()> {
        if !self.present {
            return Ok(());
        }
        fs::create_dir(path).map_err(|_| IO)?;
        for (name, entry) in &self.files {
            let mut out = path.to_owned();
            for part in name.split('/') {
                check_name(part)?;
                out.push(part)
            }
            if entry.hash.is_empty() {
                fs::create_dir(out).map_err(|_| IO)?;
                continue;
            }
            let mut f = File::create_new(out).map_err(|_| IO)?;
            let mut digest = Sha256::new();
            let mut size = 0;
            for key in &entry.chunks {
                let bytes = block(db, key)?;
                size += bytes.len() as u64;
                if size > entry.size {
                    return Err(BROKEN);
                }
                digest.update(&bytes);
                f.write_all(&bytes).map_err(|_| IO)?;
            }
            if size != entry.size || format!("{:x}", digest.finalize()) != entry.hash {
                return Err(BROKEN);
            }
        }
        Ok(())
    }
    pub fn verify(&self, base: &Path, py: bool) -> Result<()> {
        files::check_directory(base)?;
        if base.is_dir() != self.present || (self.present && collect(base, None, py)? != self.files)
        {
            return Err(VERIFY);
        }
        Ok(())
    }
}

pub(super) fn diff(old: &Image, new: &Image) -> Value {
    fn changes(a: &BTreeMap<String, String>, b: &BTreeMap<String, String>) -> Vec<Value> {
        a.keys()
            .chain(b.keys())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .filter(|k| a.get(*k) != b.get(*k))
            .map(|k| json!({"name":k,"from":a.get(k),"to":b.get(k)}))
            .collect()
    }
    let hashes = |image: &Image| {
        image
            .files
            .iter()
            .map(|(k, v)| (k.clone(), v.hash.clone()))
            .collect()
    };
    let files = changes(&hashes(old), &hashes(new));
    json!({"from":old.summary(),"to":new.summary(),"packages":changes(&old.packages,&new.packages),
        "config":changes(&old.config,&new.config),"files":files})
}
