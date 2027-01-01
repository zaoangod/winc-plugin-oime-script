//! 与 Winc 通过标准输入输出同步文档和设置，格式化请求只读内存快照。
use crate::{Json, format, text};
use std::{
    collections::HashMap,
    io::{self, BufRead, Read, Write},
};

const OUT_OF_SYNC: &str = "Script document out of sync";
const MAX_REPLY: usize = 1 << 20;

struct Document {
    text: String,
    revision: Json,
}

impl Document {
    fn update(&mut self, p: &Json) -> Result<(), String> {
        let text = if let Some(s) = p["text"].text() {
            text::normalize(s)
        } else {
            if p["baseRevision"] != self.revision {
                return Err(OUT_OF_SYNC.into());
            }
            // 整批应用成功后才替换快照，错误的区间不能污染后续请求。
            let mut snapshot = self.text.clone();
            for edit in p["changes"].array() {
                text::replace(&mut snapshot, edit)?
            }
            snapshot
        };
        self.revision = p["revision"].clone();
        self.text = text;
        Ok(())
    }
}

struct Server {
    docs: HashMap<usize, Document>,
    zh: bool,
    settings: Json,
}

fn error(id: &Json, code: i32, message: &str) -> Json {
    obj! {"jsonrpc":"2.0","id":id.clone(),"error":obj!{"code":code,"message":message}}
}

impl Server {
    fn handle(&mut self, msg: &Json) -> Result<Option<Json>, String> {
        let p = &msg["params"];
        let id = &msg["id"];
        let key = || p["document"].number().ok_or("Missing document");
        let Some(method) = msg["method"].text() else {
            return Ok(None);
        };
        match method {
            "winc/initialize" | "winc/settingsChanged" => {
                self.settings = p["settings"].clone();
                if method == "winc/initialize" {
                    self.zh = p["locale"].text().unwrap_or("zh").starts_with("zh")
                }
            }
            "winc/documentOpened" => {
                let text = text::normalize(p["text"].text().ok_or(OUT_OF_SYNC)?);
                self.docs.insert(
                    key()?,
                    Document {
                        text,
                        revision: p["revision"].clone(),
                    },
                );
            }
            "winc/documentChanged" => {
                let doc = self.docs.get_mut(&key()?).ok_or(OUT_OF_SYNC)?;
                doc.update(p)?;
            }
            "winc/documentClosed" => {
                self.docs.remove(&key()?);
            }
            "winc/format" => {
                let doc = self.docs.get(&key()?).ok_or(OUT_OF_SYNC)?;
                if doc.revision != p["revision"] {
                    return Err(OUT_OF_SYNC.into());
                }
                let edits = format::format(&doc.text, p, &self.settings)?;
                return Ok(Some(
                    obj! {"jsonrpc":"2.0","id":id.clone(),"result":obj!{"edits":edits}},
                ));
            }
            _ if *id != Json::Null => return Ok(Some(error(id, -32601, "Method not found"))),
            _ => {}
        }
        Ok(None)
    }
    fn reply(&mut self, msg: &Json) -> Option<String> {
        let id = &msg["id"];
        let response = match self.handle(msg) {
            Ok(value) => value?,
            Err(message) if *id != Json::Null => error(id, -32000, &message),
            Err(message) => {
                eprintln!("oime-script: {message}");
                return None;
            }
        };
        let body = response.encode();
        if body.len() > MAX_REPLY {
            let message = if self.zh {
                "格式化改动超过 Winc 的 1 MiB 限制，请分段格式化。"
            } else {
                "Winc's 1 MiB reply limit was exceeded. Format smaller selections."
            };
            return Some(error(id, -32000, message).encode());
        }
        Some(body)
    }
}

fn read_frame(input: &mut impl BufRead) -> io::Result<Option<Json>> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "Invalid Content-Length");
    let mut size = None;
    let mut header = String::new();
    loop {
        header.clear();
        if input.by_ref().take(8192).read_line(&mut header)? == 0 {
            return Ok(None);
        }
        if !header.ends_with('\n') {
            return Err(invalid());
        }
        if header.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = header.split_once(':')
            && k.eq_ignore_ascii_case("Content-Length")
        {
            size = v.trim().parse::<usize>().ok();
        }
    }
    let mut data = vec![0; size.filter(|&n| n <= 128 << 20).ok_or_else(invalid)?];
    input.read_exact(&mut data)?;
    let body = std::str::from_utf8(&data).map_err(io::Error::other)?;
    Json::parse(body).map(Some).map_err(io::Error::other)
}

pub fn serve() -> io::Result<()> {
    let mut server = Server {
        docs: HashMap::new(),
        zh: true,
        settings: Json::Null,
    };
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    while let Some(msg) = read_frame(&mut input)? {
        if msg["method"].text() == Some("winc/exit") {
            break;
        }
        if let Some(body) = server.reply(&msg) {
            write!(output, "Content-Length: {}\r\n\r\n{}", body.len(), body)?;
            output.flush()?;
        }
    }
    Ok(())
}
